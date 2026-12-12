//! Error type shared by all svgterm crates.

use std::fmt;

/// Errors produced by svgterm crates.
#[derive(Debug)]
pub enum Error {
    /// The caller supplied something invalid (bad path, empty input, ...).
    InvalidInput(String),
    /// A file or byte stream could not be parsed.
    Parse(String),
    /// A safety limit was hit (see `limits` and docs/SAFETY.md).
    LimitExceeded(String),
    /// The requested capability exists as a design but is not compiled in.
    Unsupported(String),
    /// Underlying I/O failure.
    Io(std::io::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::InvalidInput(m) => write!(f, "invalid input: {m}"),
            Error::Parse(m) => write!(f, "parse error: {m}"),
            Error::LimitExceeded(m) => write!(f, "limit exceeded: {m}"),
            Error::Unsupported(m) => write!(f, "unsupported: {m}"),
            Error::Io(e) => write!(f, "io error: {e}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e)
    }
}

/// Convenience alias.
pub type Result<T> = std::result::Result<T, Error>;
