//! asciinema cast types, the session model and cast serialization.

use serde::Deserialize;
use std::collections::BTreeMap;

fn d80() -> usize {
    80
}
fn d24() -> usize {
    24
}

/// asciinema cast header (v1 and v2 shapes tolerated).
#[derive(Debug, Clone, Deserialize)]
pub struct CastHeader {
    pub version: u8,
    #[serde(default = "d80")]
    pub width: usize,
    #[serde(default = "d24")]
    pub height: usize,
    #[serde(default)]
    pub timestamp: Option<u64>,
    #[serde(default)]
    pub duration: Option<f64>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub command: Option<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
}

impl CastHeader {
    /// A synthetic v2 header.
    pub fn new(width: usize, height: usize) -> CastHeader {
        CastHeader {
            version: 2,
            width,
            height,
            timestamp: None,
            duration: None,
            title: None,
            command: None,
            env: BTreeMap::new(),
        }
    }
}

/// Event kind (asciinema v2 second field).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventKind {
    /// Terminal output ("o").
    Output,
    /// Terminal input ("i") - parsed but not rendered.
    Input,
    /// Marker ("m") - parsed but not rendered.
    Marker,
    /// Resize ("r", data "WxH").
    Resize,
}

/// A single timestamped event.
#[derive(Debug, Clone)]
pub struct CastEvent {
    pub time: f64,
    pub kind: EventKind,
    pub data: String,
}

impl CastEvent {
    pub fn output(time: f64, data: impl Into<String>) -> CastEvent {
        CastEvent {
            time,
            kind: EventKind::Output,
            data: data.into(),
        }
    }
}

/// A terminal session: header + timestamped events. This is the interchange
/// format between connectors (producers), the generator and the player.
#[derive(Debug, Clone)]
pub struct Session {
    pub header: CastHeader,
    pub events: Vec<CastEvent>,
}

impl Session {
    pub fn new(width: usize, height: usize) -> Session {
        Session {
            header: CastHeader::new(width, height),
            events: Vec::new(),
        }
    }

    /// Timestamp of the last event (0.0 when empty).
    pub fn last_time(&self) -> f64 {
        self.events.iter().map(|e| e.time).fold(0.0, f64::max)
    }
}

/// Parse an asciinema resize payload like "120x30".
pub fn parse_resize(s: &str) -> Option<(usize, usize)> {
    let (a, b) = s.trim().split_once('x')?;
    let w: usize = a.trim().parse().ok()?;
    let h: usize = b.trim().parse().ok()?;
    if (2..=crate::limits::MAX_COLS).contains(&w) && (1..=crate::limits::MAX_ROWS).contains(&h) {
        Some((w, h))
    } else {
        None
    }
}

/// Serialize a session as an asciinema v2 cast (JSONL).
pub fn to_cast_string(s: &Session) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "{{\"version\": 2, \"width\": {}, \"height\": {}}}\n",
        s.header.width, s.header.height
    ));
    for e in &s.events {
        let kind = match e.kind {
            EventKind::Output => "o",
            EventKind::Input => "i",
            EventKind::Marker => "m",
            EventKind::Resize => "r",
        };
        let data = serde_json::Value::String(e.data.clone()).to_string();
        out.push_str(&format!("[{:.6}, \"{}\", {}]\n", e.time, kind, data));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_defaults() {
        let h: CastHeader = serde_json::from_str("{\"version\": 2}").unwrap();
        assert_eq!((h.width, h.height), (80, 24));
    }

    #[test]
    fn parse_resize_ok() {
        assert_eq!(parse_resize("120x30"), Some((120, 30)));
        assert_eq!(parse_resize("120x30 "), Some((120, 30)));
        assert_eq!(parse_resize("1x30"), None);
        assert_eq!(parse_resize("bogus"), None);
    }

    #[test]
    fn to_cast_string_roundtrip_shape() {
        let mut s = Session::new(80, 24);
        s.events.push(CastEvent::output(0.5, "hi\n"));
        let txt = to_cast_string(&s);
        assert!(txt.starts_with("{\"version\": 2, \"width\": 80, \"height\": 24}\n"));
        assert!(txt.contains("[0.500000, \"o\", \"hi\\n\"]"));
    }

    #[test]
    fn last_time() {
        let mut s = Session::new(10, 10);
        s.events.push(CastEvent::output(1.5, "a"));
        s.events.push(CastEvent::output(0.5, "b"));
        assert_eq!(s.last_time(), 1.5);
    }
}
