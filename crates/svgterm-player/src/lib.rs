//! svgterm-player: render terminal sessions as self-contained animated SVG.
//!
//! The output is a single SVG file using SMIL animations (no JavaScript, no
//! external assets) that plays in any modern browser. Elements are emitted
//! diff-based with lifetime animations rather than as per-frame snapshots;
//! see [`tracker`] for the fusion optimizations.

mod emit;
mod tracker;

use svgterm_core::theme;
use svgterm_core::{parse_resize, EventKind, Grid, Result, Session, Terminal, Theme};

/// Options controlling SVG rendering.
#[derive(Clone, Debug)]
pub struct RenderOptions {
    /// Theme name (see `svgterm themes`).
    pub theme_name: String,
    /// Font size in px.
    pub font_size: f64,
    /// Line height multiplier.
    pub line_height: f64,
    /// Cell width as a fraction of font size.
    pub char_ratio: f64,
    /// Canvas padding in px.
    pub padding: f64,
    /// Seconds of idle hold after the last event.
    pub tail_secs: f64,
    /// Draw the terminal window chrome (title bar + dots).
    pub window: bool,
    /// Render the cursor block.
    pub show_cursor: bool,
    /// Make the cursor blink.
    pub cursor_blink: bool,
    /// SVG `<title>` (falls back to the session's OSC title).
    pub title: Option<String>,
    /// Reappearance merge window in seconds (full-redraw compression).
    pub merge_window: f64,
    /// Safety cap on animated elements.
    pub max_elements: usize,
    /// Restrict rendering to an absolute time range `(from, to)`.
    pub time_range: Option<(f64, f64)>,
}

impl Default for RenderOptions {
    fn default() -> Self {
        RenderOptions {
            theme_name: "dracula".to_string(),
            font_size: 14.0,
            line_height: 1.3,
            char_ratio: 0.6,
            padding: 12.0,
            tail_secs: 2.0,
            window: false,
            show_cursor: true,
            cursor_blink: true,
            title: None,
            merge_window: 0.12,
            max_elements: 100_000,
            time_range: None,
        }
    }
}

/// Result of a successful render.
#[derive(Clone, Debug)]
pub struct Rendered {
    pub svg: String,
    /// Number of animated/static elements emitted.
    pub elements: usize,
    /// Total timeline duration in seconds (events + tail).
    pub duration: f64,
    pub width_px: f64,
    pub height_px: f64,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct CPoint {
    pub t: f64,
    pub x: usize,
    pub y: usize,
    pub visible: bool,
}

fn resolve_theme(opts: &RenderOptions) -> Result<&'static Theme> {
    theme::by_name(&opts.theme_name).ok_or_else(|| {
        svgterm_core::Error::InvalidInput(format!(
            "unknown theme '{}' (available: {})",
            opts.theme_name,
            theme::names().join(", ")
        ))
    })
}

fn size_px(opts: &RenderOptions, cols: usize, rows: usize) -> (f64, f64) {
    let m = emit::metrics(opts);
    (
        m.pad * 2.0 + cols as f64 * m.cw,
        m.bar + m.pad * 2.0 + rows as f64 * m.lh,
    )
}

/// Render a session as an animated SVG.
pub fn render(session: &Session, opts: &RenderOptions) -> Result<Rendered> {
    let th = resolve_theme(opts)?;
    let (from, to) = opts.time_range.unwrap_or((0.0, f64::INFINITY));
    let mut term = Terminal::new(session.header.width, session.header.height);
    let mut tr = tracker::Tracker::new(opts.merge_window, opts.max_elements);
    let mut pts = vec![CPoint {
        t: from,
        x: 0,
        y: 0,
        visible: true,
    }];
    let mut last_t = from;
    let mut cols = term.grid.width;
    let mut rows = term.grid.height;

    for ev in &session.events {
        if ev.time < from || ev.time > to {
            continue;
        }
        match ev.kind {
            EventKind::Output => {
                term.feed(ev.data.as_bytes());
                let runs = term.grid.runs();
                tr.update(ev.time, &runs)?;
                pts.push(CPoint {
                    t: ev.time,
                    x: term.cursor_x,
                    y: term.cursor_y,
                    visible: term.cursor_visible,
                });
                if ev.time > last_t {
                    last_t = ev.time;
                }
            }
            EventKind::Resize => {
                if let Some((w, h)) = parse_resize(&ev.data) {
                    term.resize(w, h);
                    cols = cols.max(term.grid.width);
                    rows = rows.max(term.grid.height);
                }
            }
            _ => {}
        }
    }

    let els = tr.elements().to_vec();
    if els.is_empty() {
        return Err(svgterm_core::Error::InvalidInput(
            "session produced no visible output (input/marker events only?)".into(),
        ));
    }
    let total = (last_t + opts.tail_secs).max(0.2);
    let title = opts.title.clone().or_else(|| term.title.clone());
    let svg = emit::build(
        &els,
        &pts,
        total,
        th,
        opts,
        cols,
        rows,
        title.as_deref(),
        true,
    );
    let (wpx, hpx) = size_px(opts, cols, rows);
    Ok(Rendered {
        svg,
        elements: els.len(),
        duration: total,
        width_px: wpx,
        height_px: hpx,
    })
}

/// Replay a session without tracking and return the final terminal state
/// (used by `--static` rendering and the vectorizer).
pub fn replay_final(session: &Session, range: Option<(f64, f64)>) -> Result<Terminal> {
    let (from, to) = range.unwrap_or((0.0, f64::INFINITY));
    let mut term = Terminal::new(session.header.width, session.header.height);
    for ev in &session.events {
        if ev.time < from || ev.time > to {
            continue;
        }
        match ev.kind {
            EventKind::Output => term.feed(ev.data.as_bytes()),
            EventKind::Resize => {
                if let Some((w, h)) = parse_resize(&ev.data) {
                    term.resize(w, h);
                }
            }
            _ => {}
        }
    }
    Ok(term)
}

/// Render a single grid snapshot as a static SVG (no animations).
pub fn render_grid_static(
    grid: &Grid,
    cursor: Option<(usize, usize)>,
    opts: &RenderOptions,
    title: Option<&str>,
) -> Result<Rendered> {
    let th = resolve_theme(opts)?;
    let runs = grid.runs();
    let els: Vec<tracker::Element> = runs
        .iter()
        .map(|r| tracker::Element {
            row: r.row,
            col: r.col,
            text: r.text.clone(),
            style: r.style,
            cells: r.cells,
            born: 0.0,
            died: None,
        })
        .collect();
    if els.is_empty() && cursor.is_none() {
        return Err(svgterm_core::Error::InvalidInput(
            "nothing visible to render (blank grid)".into(),
        ));
    }
    let pts = match cursor {
        Some((x, y)) => vec![CPoint {
            t: 0.0,
            x,
            y,
            visible: opts.show_cursor,
        }],
        None => Vec::new(),
    };
    let svg = emit::build(
        &els,
        &pts,
        0.0,
        th,
        opts,
        grid.width,
        grid.height,
        title,
        false,
    );
    let (wpx, hpx) = size_px(opts, grid.width, grid.height);
    Ok(Rendered {
        svg,
        elements: els.len(),
        duration: 0.0,
        width_px: wpx,
        height_px: hpx,
    })
}

/// Re-exported for consumers that need theme role resolution.
pub use svgterm_core::theme::Role as ThemeRole;

#[cfg(test)]
mod tests {
    use super::*;
    use svgterm_core::CastEvent;

    fn session(w: usize, h: usize, events: Vec<CastEvent>) -> Session {
        let mut s = Session::new(w, h);
        s.events = events;
        s
    }

    #[test]
    fn renders_animated_svg() {
        let s = session(
            40,
            4,
            vec![
                CastEvent::output(0.1, "hello"),
                CastEvent::output(0.5, " world"),
            ],
        );
        let r = render(&s, &RenderOptions::default()).unwrap();
        assert!(r.svg.starts_with("<svg"));
        assert!(r.svg.ends_with("</svg>"));
        assert!(r.svg.contains("hello"));
        assert!(r.svg.contains("begin=\""));
        assert!(r.svg.contains("values=")); // cursor path
        assert_eq!(r.elements, 2); // "hello" then "hello world" (appended run)
    }

    #[test]
    fn escapes_markup() {
        let s = session(40, 4, vec![CastEvent::output(0.1, "<script>&\"'</script>")]);
        let r = render(&s, &RenderOptions::default()).unwrap();
        assert!(!r.svg.contains("<script>"));
        assert!(r.svg.contains("&lt;script&gt;"));
        assert!(r.svg.contains("&amp;"));
    }

    #[test]
    fn merge_window_collapses_redraws() {
        let s = session(
            40,
            4,
            vec![
                CastEvent::output(0.1, "\x1b[2J\x1b[Hhello"),
                CastEvent::output(0.3, "\x1b[2J\x1b[Hworld"),
                CastEvent::output(0.35, "\x1b[2J\x1b[Hhello"), // back within window
            ],
        );
        let r = render(&s, &RenderOptions::default()).unwrap();
        // "hello" + "world" only: the second "hello" resurrects the first.
        assert_eq!(r.elements, 2);
        assert_eq!(r.svg.matches("<text").count(), 2);
    }

    #[test]
    fn colored_bg_emits_rect() {
        let s = session(40, 4, vec![CastEvent::output(0.1, "\x1b[44m  x  \x1b[0m")]);
        let r = render(&s, &RenderOptions::default()).unwrap();
        assert!(r.svg.contains("<rect"));
        assert!(r.svg.contains("fill=\"#bd93f9\"")); // dracula blue
    }

    #[test]
    fn unknown_theme_errors_with_list() {
        let s = session(40, 4, vec![CastEvent::output(0.1, "x")]);
        let o = RenderOptions {
            theme_name: "nope".into(),
            ..RenderOptions::default()
        };
        let err = render(&s, &o).unwrap_err().to_string();
        assert!(err.contains("dracula"), "err: {err}");
    }

    #[test]
    fn static_render_has_no_animations() {
        let mut t = Terminal::new(20, 2);
        t.feed(b"static!");
        let r = render_grid_static(&t.grid, Some((7, 0)), &RenderOptions::default(), None).unwrap();
        assert!(r.svg.contains("static!"));
        assert!(!r.svg.contains("<animate"));
    }

    #[test]
    fn osc_title_used_as_svg_title() {
        let s = session(40, 4, vec![CastEvent::output(0.1, "\x1b]0;demo\x07hi")]);
        let r = render(&s, &RenderOptions::default()).unwrap();
        assert!(r.svg.contains("<title>demo</title>"));
    }

    #[test]
    fn time_range_filters_events() {
        let s = session(
            40,
            4,
            vec![
                CastEvent::output(0.1, "early"),
                CastEvent::output(5.0, "late"),
            ],
        );
        let o = RenderOptions {
            time_range: Some((0.0, 1.0)),
            ..RenderOptions::default()
        };
        let r = render(&s, &o).unwrap();
        assert!(r.svg.contains("early"));
        assert!(!r.svg.contains("late"));
    }
}
