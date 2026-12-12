//! svgterm-core: the terminal model shared by every svgterm crate.
//!
//! This crate is CPU-only, dependency-light and fully deterministic:
//! - [`grid`]: cell grid and style-merged text runs
//! - [`vt`]: an incremental VT100/xterm escape-sequence parser
//! - [`cast`]: asciinema cast types (v1/v2) plus session model
//! - [`theme`]: color themes and 256-color resolution
//! - [`cell`]: colors, styles and cells

pub mod cast;
pub mod cell;
pub mod error;
pub mod grid;
pub mod theme;
pub mod vt;

pub use cast::{parse_resize, CastEvent, CastHeader, EventKind, Session};
pub use cell::{Cell, Color, Style};
pub use error::{Error, Result};
pub use grid::{Grid, Run};
pub use theme::{themes, Theme};
pub use vt::Terminal;

/// Hard safety limits shared across crates (see docs/SAFETY.md).
pub mod limits {
    /// Maximum grid width in columns.
    pub const MAX_COLS: usize = 500;
    /// Maximum grid height in rows.
    pub const MAX_ROWS: usize = 500;
    /// Maximum number of events kept per session.
    pub const MAX_EVENTS: usize = 200_000;
    /// Maximum accepted input file size (64 MiB).
    pub const MAX_INPUT_BYTES: u64 = 64 * 1024 * 1024;
    /// Cap on the incremental parser's pending buffer.
    pub const MAX_PENDING: usize = 4 * 1024 * 1024;
}
