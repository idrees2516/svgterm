//! asciinema cast parsing (v2 and tolerant v1).

use std::io::BufRead;

use svgterm_core::cast::{CastEvent, CastHeader, EventKind, Session};
use svgterm_core::limits::MAX_EVENTS;
use svgterm_core::{Error, Result};

/// Parse an asciinema cast from any buffered reader.
///
/// v2: JSON header line, then `[time, "o"|"i"|"m"|"r", data]` lines.
/// v1: JSON header line, then `{"time": t, "data": "...", ...}` lines
/// (parsed tolerantly).
pub fn parse_cast<R: BufRead>(mut r: R) -> Result<Session> {
    let mut first = String::new();
    let n = r.read_line(&mut first)?;
    if n == 0 || first.trim().is_empty() {
        return Err(Error::Parse("empty cast file".into()));
    }
    let header: CastHeader = serde_json::from_str(first.trim())
        .map_err(|e| Error::Parse(format!("cast header line: {e}")))?;
    if header.version == 0 || header.version > 2 {
        return Err(Error::Unsupported(format!(
            "cast version {} (supported: 1, 2)",
            header.version
        )));
    }

    let mut events: Vec<CastEvent> = Vec::new();
    for (idx, line) in r.lines().enumerate() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let ln = idx + 2; // +1 for 0-based, +1 for header line
        if header.version == 2 {
            let v: (f64, String, String) = serde_json::from_str(line.trim())
                .map_err(|e| Error::Parse(format!("cast line {ln}: {e}")))?;
            if v.0 < 0.0 {
                return Err(Error::Parse(format!("cast line {ln}: negative time")));
            }
            let kind = match v.1.as_str() {
                "o" => EventKind::Output,
                "i" => EventKind::Input,
                "m" => EventKind::Marker,
                "r" => EventKind::Resize,
                other => {
                    return Err(Error::Parse(format!(
                        "cast line {ln}: unknown event kind '{other}'"
                    )))
                }
            };
            events.push(CastEvent {
                time: v.0,
                kind,
                data: v.2,
            });
        } else {
            let v: serde_json::Value = serde_json::from_str(line.trim())
                .map_err(|e| Error::Parse(format!("cast line {ln}: {e}")))?;
            let time = v
                .get("time")
                .and_then(|x| x.as_f64())
                .ok_or_else(|| Error::Parse(format!("cast line {ln}: missing 'time'")))?;
            let data = v
                .get("data")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
            let kind = match v.get("event").and_then(|x| x.as_str()) {
                Some("i") => EventKind::Input,
                _ => EventKind::Output,
            };
            events.push(CastEvent { time, kind, data });
        }
        if events.len() > MAX_EVENTS {
            return Err(Error::LimitExceeded(format!(
                "cast exceeds {MAX_EVENTS} events"
            )));
        }
    }

    // Casts are normally ordered; tolerate unsorted writers with a stable sort.
    let sorted = events.windows(2).all(|w| w[0].time <= w[1].time);
    if !sorted {
        events.sort_by(|a, b| {
            a.time
                .partial_cmp(&b.time)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
    }
    Ok(Session { header, events })
}

#[cfg(test)]
mod tests {
    use super::*;

    const V2: &str = concat!(
        "{\"version\": 2, \"width\": 40, \"height\": 5, \"env\": {\"TERM\": \"xterm-256color\"}}\n",
        "[0.2, \"o\", \"hello\\r\\n\"]\n",
        "[0.4, \"o\", \"world\\r\\n\"]\n",
        "[0.5, \"i\", \"ls\\r\"]\n",
        "[0.6, \"m\", \"checkpoint\"]\n",
        "[0.7, \"r\", \"100x30\"]\n",
    );

    #[test]
    fn parses_v2() {
        let s = parse_cast(V2.as_bytes()).unwrap();
        assert_eq!((s.header.width, s.header.height), (40, 5));
        assert_eq!(s.events.len(), 5);
        assert_eq!(s.events[0].data, "hello\r\n");
        assert_eq!(s.events[0].kind, EventKind::Output);
        assert_eq!(s.events[4].kind, EventKind::Resize);
        assert_eq!(
            s.header.env.get("TERM").map(String::as_str),
            Some("xterm-256color")
        );
    }

    #[test]
    fn parses_v1_tolerantly() {
        let v1 = concat!(
            "{\"version\": 1, \"width\": 20, \"height\": 4, \"duration\": 1.5}\n",
            "{\"time\": 0.1, \"data\": \"a\"}\n",
            "{\"time\": 0.4, \"data\": \"b\", \"event\": \"i\"}\n",
        );
        let s = parse_cast(v1.as_bytes()).unwrap();
        assert_eq!(s.events.len(), 2);
        assert_eq!(s.events[0].kind, EventKind::Output);
        assert_eq!(s.events[1].kind, EventKind::Input);
        assert_eq!(s.events[1].data, "b");
    }

    #[test]
    fn rejects_bad_version() {
        let err =
            parse_cast("{\"version\": 3, \"width\": 20, \"height\": 4}\n".as_bytes()).unwrap_err();
        assert!(err.to_string().contains("version 3"));
    }

    #[test]
    fn rejects_unknown_kind() {
        let bad = concat!(
            "{\"version\": 2, \"width\": 20, \"height\": 4}\n",
            "[0.1, \"z\", \"?\"]\n",
        );
        assert!(parse_cast(bad.as_bytes()).is_err());
    }

    #[test]
    fn empty_cast_errors() {
        assert!(parse_cast("".as_bytes()).is_err());
    }
}
