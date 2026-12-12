//! typescript (util-linux `script`) log parsing.
//!
//! A typescript log is the raw bytes the terminal printed. When a timing
//! file is available (old `script -t` format `"<delta> <bytes>"` per line,
//! or util-linux `--log-timing` which prefixes relative times with `+` and
//! interleaves header lines we skip) the log is replayed at the recorded
//! pace; otherwise lines are replayed with a documented heuristic of one
//! line per 0.08s.

use svgterm_core::cast::{CastEvent, CastHeader, Session};
use svgterm_core::limits::MAX_EVENTS;
use svgterm_core::{Error, Result};

/// Parse a typescript log with optional timing data.
pub fn parse_typescript(
    log: &str,
    timing: Option<&str>,
    width: usize,
    height: usize,
) -> Result<Session> {
    let mut events: Vec<CastEvent> = Vec::new();
    match timing {
        None => {
            // Heuristic replay (documented, not recorded).
            let mut t = 0.0f64;
            for chunk in split_chunks(log) {
                events.push(CastEvent::output(t, chunk));
                t += 0.08;
                if events.len() >= MAX_EVENTS {
                    return Err(Error::LimitExceeded(format!(
                        "typescript exceeds {MAX_EVENTS} lines (record with timing or split the log)"
                    )));
                }
            }
        }
        Some(timing) => {
            let deltas = parse_timing(timing)?;
            let bytes = log.as_bytes();
            let mut i = 0usize;
            let mut t = 0.0f64;
            let mut pending: Vec<u8> = Vec::new();
            for (d, n) in deltas {
                t += d;
                let end = (i + n).min(bytes.len());
                pending.extend_from_slice(&bytes[i..end]);
                i = end;
                drain_utf8(&mut pending, t, &mut events);
            }
            if i < bytes.len() || !pending.is_empty() {
                pending.extend_from_slice(&bytes[i..]);
                let s = String::from_utf8_lossy(&pending).into_owned();
                if !s.is_empty() {
                    events.push(CastEvent::output(t, s));
                }
            }
        }
    }
    if events.is_empty() {
        return Err(Error::Parse("typescript log is empty".into()));
    }
    Ok(Session {
        header: CastHeader::new(width, height),
        events,
    })
}

/// Split the log into line-sized chunks, keeping the newline.
fn split_chunks(log: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for c in log.chars() {
        cur.push(c);
        if c == '\n' {
            out.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Parse timing lines: `<delta-seconds> <byte-count>`, tolerating the
/// util-linux relative format (`+0.003125 12`) and skipping header lines.
fn parse_timing(timing: &str) -> Result<Vec<(f64, usize)>> {
    let mut out = Vec::new();
    for line in timing.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let mut it = line.split_whitespace();
        let a = match it.next() {
            Some(a) => a.trim_start_matches('+'),
            None => continue,
        };
        let b = match it.next() {
            Some(b) => b,
            None => continue,
        };
        let d: f64 = match a.parse() {
            Ok(d) => d,
            Err(_) => continue, // header/marker line
        };
        let n: usize = match b.parse() {
            Ok(n) => n,
            Err(_) => continue,
        };
        out.push((d.max(0.0), n));
    }
    if out.is_empty() {
        return Err(Error::Parse(
            "timing file has no usable '<delta> <bytes>' lines".into(),
        ));
    }
    Ok(out)
}

fn drain_utf8(pending: &mut Vec<u8>, t: f64, events: &mut Vec<CastEvent>) {
    match std::str::from_utf8(pending) {
        Ok(s) => {
            if !s.is_empty() {
                events.push(CastEvent::output(t, s.to_string()));
            }
            pending.clear();
        }
        Err(e) => {
            let ok = e.valid_up_to();
            if ok > 0 {
                let s = String::from_utf8(pending[..ok].to_vec()).unwrap_or_default();
                events.push(CastEvent::output(t, s));
                pending.drain(..ok);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heuristic_without_timing() {
        let s = parse_typescript("a\r\nb\r\n", None, 80, 24).unwrap();
        assert_eq!(s.events.len(), 2);
        assert_eq!(s.events[0].data, "a\r\n");
        assert!((s.events[1].time - 0.08).abs() < 1e-9);
    }

    #[test]
    fn with_old_script_timing() {
        let timing = "0.500000 2\n0.250000 3\n";
        let s = parse_typescript("abcdef", Some(timing), 80, 24).unwrap();
        // "ab" at 0.5, "cde" at 0.75, trailing "f" flushed at last time
        assert_eq!(s.events.len(), 3);
        assert_eq!(s.events[0].data, "ab");
        assert!((s.events[0].time - 0.5).abs() < 1e-9);
        assert_eq!(s.events[1].data, "cde");
        assert!((s.events[1].time - 0.75).abs() < 1e-9);
        assert_eq!(s.events[2].data, "f");
    }

    #[test]
    fn trailing_bytes_flushed() {
        let timing = "0.5 2\n";
        let s = parse_typescript("abcdef", Some(timing), 80, 24).unwrap();
        // "ab" at 0.5, remainder "cdef" flushed at 0.5
        assert_eq!(s.events.len(), 2);
        assert_eq!(s.events[1].data, "cdef");
    }

    #[test]
    fn util_linux_timing_tolerated() {
        let timing = "+0.003125 12\nH2026-12-12 10:00:00 terminal size 80x24\n+0.5 3\n";
        let s = parse_typescript("a very long line indeed!!", Some(timing), 80, 24).unwrap();
        assert_eq!(s.events.len(), 3);
        assert_eq!(s.events[0].data, "a very long ");
        assert!((s.events[0].time - 0.003125).abs() < 1e-9);
        assert_eq!(s.events[1].data, "lin");
        assert!((s.events[1].time - 0.503125).abs() < 1e-9);
        // trailing bytes flushed at the last timestamp
        assert_eq!(s.events[2].data, "e indeed!!");
    }

    #[test]
    fn bad_timing_errors() {
        assert!(parse_typescript("x", Some("garbage\nlines"), 80, 24).is_err());
    }

    #[test]
    fn empty_log_errors() {
        assert!(parse_typescript("", None, 80, 24).is_err());
    }
}
