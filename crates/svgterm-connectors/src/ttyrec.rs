//! ttyrec parsing (big- and little-endian, auto-detected).
//!
//! ttyrec files are a sequence of records: 12-byte header (u32 sec, u32
//! usec, u32 len, in the file's endianness) followed by `len` raw terminal
//! bytes. Records may split UTF-8 sequences mid-character; the parser
//! reassembles characters across record boundaries.

use std::io::Read;

use svgterm_core::cast::{CastEvent, CastHeader, Session};
use svgterm_core::limits::{MAX_EVENTS, MAX_INPUT_BYTES};
use svgterm_core::{Error, Result};

fn be32(b: &[u8]) -> u32 {
    u32::from_be_bytes([b[0], b[1], b[2], b[3]])
}
fn le32(b: &[u8]) -> u32 {
    u32::from_le_bytes([b[0], b[1], b[2], b[3]])
}

fn plausible(s: u32, u: u32, l: u32) -> bool {
    s < 100_000_000 && u < 2_000_000 && l > 0 && l < 1_000_000
}

/// Emit as much of `pending` as forms complete UTF-8 at time `t`.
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

/// Parse a ttyrec stream. ttyrec has no width/height metadata, so callers
/// pass the geometry (default 80x24; override with `--width/--height`).
pub fn parse_ttyrec<R: Read>(r: &mut R, width: usize, height: usize) -> Result<Session> {
    let mut events: Vec<CastEvent> = Vec::new();
    let mut pending: Vec<u8> = Vec::new();
    let mut rec = [0u8; 12];
    let mut little = false;
    let mut first = true;
    let mut total: u64 = 0;
    let mut last_t = 0.0f64;

    loop {
        let n = r.read(&mut rec)?;
        if n == 0 {
            break;
        }
        if n < 12 {
            return Err(Error::Parse("truncated ttyrec record header".into()));
        }
        let (s, u, len) = if first {
            let be = (be32(&rec[0..4]), be32(&rec[4..8]), be32(&rec[8..12]));
            let le = (le32(&rec[0..4]), le32(&rec[4..8]), le32(&rec[8..12]));
            if plausible(be.0, be.1, be.2) {
                little = false;
                be
            } else if plausible(le.0, le.1, le.2) {
                little = true;
                le
            } else {
                return Err(Error::Parse(
                    "not a ttyrec file (implausible first record)".into(),
                ));
            }
        } else if little {
            (le32(&rec[0..4]), le32(&rec[4..8]), le32(&rec[8..12]))
        } else {
            (be32(&rec[0..4]), be32(&rec[4..8]), be32(&rec[8..12]))
        };
        first = false;

        if len > 8 * 1024 * 1024 {
            return Err(Error::Parse(format!(
                "ttyrec record too large ({len} bytes)"
            )));
        }
        total += 12 + len as u64;
        if total > MAX_INPUT_BYTES {
            return Err(Error::LimitExceeded(format!(
                "ttyrec exceeds {} bytes",
                MAX_INPUT_BYTES
            )));
        }
        let mut data = vec![0u8; len as usize];
        r.read_exact(&mut data)?;

        let t = s as f64 + u as f64 / 1_000_000.0;
        last_t = t;
        pending.extend_from_slice(&data);
        drain_utf8(&mut pending, t, &mut events);
        if events.len() > MAX_EVENTS {
            return Err(Error::LimitExceeded(format!(
                "ttyrec exceeds {MAX_EVENTS} events"
            )));
        }
    }
    if !pending.is_empty() {
        events.push(CastEvent::output(
            last_t,
            String::from_utf8_lossy(&pending).into_owned(),
        ));
    }
    if events.is_empty() {
        return Err(Error::Parse("ttyrec contains no records".into()));
    }
    Ok(Session {
        header: CastHeader::new(width, height),
        events,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec_be(t: f64, data: &[u8]) -> Vec<u8> {
        let s = t.floor() as u32;
        let u = ((t - t.floor()) * 1e6) as u32;
        let mut v = Vec::new();
        v.extend_from_slice(&s.to_be_bytes());
        v.extend_from_slice(&u.to_be_bytes());
        v.extend_from_slice(&(data.len() as u32).to_be_bytes());
        v.extend_from_slice(data);
        v
    }

    fn rec_le(t: f64, data: &[u8]) -> Vec<u8> {
        let s = t.floor() as u32;
        let u = ((t - t.floor()) * 1e6) as u32;
        let mut v = Vec::new();
        v.extend_from_slice(&s.to_le_bytes());
        v.extend_from_slice(&u.to_le_bytes());
        v.extend_from_slice(&(data.len() as u32).to_le_bytes());
        v.extend_from_slice(data);
        v
    }

    #[test]
    fn parses_big_endian() {
        let mut buf = rec_be(0.0, b"hello ");
        buf.extend(rec_be(0.5, b"world\r\n"));
        let s = parse_ttyrec(&mut buf.as_slice(), 80, 24).unwrap();
        assert_eq!(s.events.len(), 2);
        assert_eq!(s.events[0].data, "hello ");
        assert_eq!(s.events[1].data, "world\r\n");
        assert!((s.events[1].time - 0.5).abs() < 1e-9);
    }

    #[test]
    fn parses_little_endian() {
        let mut buf = rec_le(0.0, b"abc");
        buf.extend(rec_le(1.25, b"def"));
        let s = parse_ttyrec(&mut buf.as_slice(), 80, 24).unwrap();
        assert_eq!(s.events.len(), 2);
        assert_eq!(s.events[1].data, "def");
    }

    #[test]
    fn reassembles_utf8_across_records() {
        let bytes = "你".as_bytes(); // 3 bytes
        let mut buf = rec_be(0.0, &bytes[..1]);
        buf.extend(rec_be(0.1, &bytes[1..]));
        let s = parse_ttyrec(&mut buf.as_slice(), 80, 24).unwrap();
        assert_eq!(s.events.len(), 1);
        assert_eq!(s.events[0].data, "你");
    }

    #[test]
    fn rejects_garbage() {
        let buf = b"just some plain text that is definitely not a ttyrec".to_vec();
        assert!(parse_ttyrec(&mut buf.as_slice(), 80, 24).is_err());
    }

    #[test]
    fn empty_stream_errors() {
        assert!(parse_ttyrec(&mut "".as_bytes(), 80, 24).is_err());
    }
}
