//! svgterm-connectors: load terminal recordings in various formats.

pub mod asciinema;
pub mod ttyrec;
pub mod typescript;

use std::fs::{self, File};
use std::io::BufReader;
use std::path::Path;

use svgterm_core::limits::MAX_INPUT_BYTES;
use svgterm_core::{Error, Result, Session};

/// Recording format.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    /// asciinema cast (v1/v2 JSONL, `.cast`).
    Cast,
    /// ttyrec binary stream (`.ttyrec`).
    Ttyrec,
    /// Raw typescript log (`.log`, `.txt`, `.typescript`).
    Typescript,
}

impl Format {
    pub fn from_name(s: &str) -> Option<Format> {
        match s.to_ascii_lowercase().as_str() {
            "cast" | "asciinema" => Some(Format::Cast),
            "ttyrec" => Some(Format::Ttyrec),
            "typescript" | "ts" | "log" | "txt" => Some(Format::Typescript),
            _ => None,
        }
    }

    pub fn name(&self) -> &'static str {
        match self {
            Format::Cast => "cast",
            Format::Ttyrec => "ttyrec",
            Format::Typescript => "typescript",
        }
    }
}

/// Geometry hints for formats that carry no metadata (ttyrec, typescript).
#[derive(Clone, Copy, Debug)]
pub struct LoadOptions {
    pub width: usize,
    pub height: usize,
}

impl Default for LoadOptions {
    fn default() -> Self {
        LoadOptions {
            width: 80,
            height: 24,
        }
    }
}

/// Load a session from a file, detecting the format.
pub fn load(path: &Path, opts: &LoadOptions) -> Result<Session> {
    load_with_format(path, None, opts)
}

/// Load a session from a file with an explicit (or detected) format.
///
/// For `Format::Typescript`, a sibling `<stem>.timing` file is picked up
/// automatically when present.
pub fn load_with_format(
    path: &Path,
    format: Option<Format>,
    opts: &LoadOptions,
) -> Result<Session> {
    if !path.exists() {
        return Err(Error::InvalidInput(format!(
            "file not found: {}",
            path.display()
        )));
    }
    let meta = fs::metadata(path)?;
    if meta.len() > MAX_INPUT_BYTES {
        return Err(Error::LimitExceeded(format!(
            "{} is {} bytes (limit {})",
            path.display(),
            meta.len(),
            MAX_INPUT_BYTES
        )));
    }
    let fmt = match format {
        Some(f) => f,
        None => detect_format(path)?,
    };
    match fmt {
        Format::Cast => {
            let f = File::open(path)?;
            asciinema::parse_cast(BufReader::new(f))
        }
        Format::Ttyrec => {
            let mut f = File::open(path)?;
            ttyrec::parse_ttyrec(&mut f, opts.width, opts.height)
        }
        Format::Typescript => {
            let log = fs::read_to_string(path)?;
            let timing_path = path.with_extension("timing");
            let timing = if timing_path.exists() {
                Some(fs::read_to_string(timing_path)?)
            } else {
                None
            };
            typescript::parse_typescript(&log, timing.as_deref(), opts.width, opts.height)
        }
    }
}

/// Detect a file's format from its extension, falling back to content
/// sniffing.
pub fn detect_format(path: &Path) -> Result<Format> {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .as_deref()
    {
        Some("cast") | Some("asciinema") => return Ok(Format::Cast),
        Some("ttyrec") => return Ok(Format::Ttyrec),
        Some("log") | Some("txt") | Some("typescript") => return Ok(Format::Typescript),
        _ => {}
    }
    // Sniff the first bytes.
    let mut head = [0u8; 64];
    let mut f = File::open(path)?;
    let n = f.read(&mut head)?;
    let head = &head[..n];
    if head.iter().any(|b| !b.is_ascii()) {
        // Binary content: could be a ttyrec if the first record is plausible.
        if head.len() >= 12 {
            let be = (
                u32::from_be_bytes([head[0], head[1], head[2], head[3]]),
                u32::from_be_bytes([head[4], head[5], head[6], head[7]]),
                u32::from_be_bytes([head[8], head[9], head[10], head[11]]),
            );
            if be.0 < 100_000_000 && be.1 < 2_000_000 && be.2 > 0 && be.2 < 1_000_000 {
                return Ok(Format::Ttyrec);
            }
        }
        return Err(Error::Parse(format!(
            "cannot detect format of {} (try --format cast|ttyrec|typescript)",
            path.display()
        )));
    }
    let text = String::from_utf8_lossy(head);
    if text.trim_start().starts_with('{') {
        return Ok(Format::Cast);
    }
    Ok(Format::Typescript)
}

use std::io::Read;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_from_name() {
        assert_eq!(Format::from_name("cast"), Some(Format::Cast));
        assert_eq!(Format::from_name("TTYREC"), Some(Format::Ttyrec));
        assert_eq!(Format::from_name("txt"), Some(Format::Typescript));
        assert_eq!(Format::from_name("png"), None);
    }

    #[test]
    fn load_missing_file() {
        let err = load(Path::new("/nonexistent/x.cast"), &LoadOptions::default())
            .unwrap_err()
            .to_string();
        assert!(err.contains("not found"));
    }

    #[test]
    fn load_cast_from_disk() {
        let dir = std::env::temp_dir().join("svgterm_conn_test");
        fs::create_dir_all(&dir).unwrap();
        let p = dir.join("demo.cast");
        fs::write(
            &p,
            "{\"version\": 2, \"width\": 10, \"height\": 3}\n[0.1, \"o\", \"hi\\r\\n\"]\n",
        )
        .unwrap();
        let s = load(&p, &LoadOptions::default()).unwrap();
        assert_eq!(s.events.len(), 1);
        // sibling .timing does not affect casts
        fs::remove_file(&p).unwrap();
    }

    #[test]
    fn typescript_picks_up_sibling_timing() {
        let dir = std::env::temp_dir().join("svgterm_conn_test");
        fs::create_dir_all(&dir).unwrap();
        let log = dir.join("session.log");
        let timing = dir.join("session.timing");
        fs::write(&log, "hello\r\nworld\r\n").unwrap();
        fs::write(&timing, "0.5 7\n0.25 7\n").unwrap();
        let s = load(&log, &LoadOptions::default()).unwrap();
        assert_eq!(s.events.len(), 2);
        assert!((s.events[0].time - 0.5).abs() < 1e-9);
        fs::remove_file(&log).unwrap();
        fs::remove_file(&timing).unwrap();
    }
}
