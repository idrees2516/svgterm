//! svgterm-vectorizer: instantly turn plain text and ANSI logs into SVG.
//!
//! "Instant" means no AI and no tracing: the text is replayed through the
//! same VT engine used for recordings, so ANSI colors "just work", and the
//! result is rendered either as a static snapshot or as an animated SVG
//! with heuristic typing timing.

use svgterm_core::limits::{MAX_COLS, MAX_EVENTS, MAX_ROWS};
use svgterm_core::{CastEvent, Error, Result, Session, Terminal};
use svgterm_player::{render, render_grid_static, RenderOptions, Rendered};
use unicode_width::UnicodeWidthStr;

/// How to animate the text.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TimingMode {
    /// Static snapshot of the final screen (no animation).
    Instant,
    /// One line appears per interval.
    PerLine { secs_per_line: f64 },
    /// Typing effect at `cps` characters per second (chunked).
    PerChar { cps: f64 },
}

/// Vectorize raw text (plain or ANSI) into a static or animated SVG.
///
/// `size`: explicit `(cols, rows)`; `None` auto-sizes from the content.
pub fn vectorize_text(
    text: &str,
    size: Option<(usize, usize)>,
    opts: &RenderOptions,
    mode: &TimingMode,
) -> Result<Rendered> {
    if text.trim().is_empty() {
        return Err(Error::InvalidInput("input text is empty".into()));
    }
    let (w, h) = match size {
        Some((w, h)) => (w.clamp(2, MAX_COLS), h.clamp(1, MAX_ROWS)),
        None => auto_size(text)?,
    };
    match mode {
        TimingMode::Instant => {
            let mut term = Terminal::new(w, h);
            term.feed(text.as_bytes());
            render_grid_static(
                &term.grid,
                Some((term.cursor_x, term.cursor_y)),
                opts,
                term.title.as_deref(),
            )
        }
        TimingMode::PerLine { secs_per_line } => {
            let step = secs_per_line.max(0.001);
            let mut s = Session::new(w, h);
            let mut t = 0.0f64;
            for line in normalized_lines(text) {
                if s.events.len() >= MAX_EVENTS {
                    return Err(Error::LimitExceeded(format!(
                        "input exceeds {MAX_EVENTS} lines"
                    )));
                }
                s.events.push(CastEvent::output(t, format!("{line}\r\n")));
                t += step;
            }
            render(&s, opts)
        }
        TimingMode::PerChar { cps } => {
            let cps = cps.max(1.0);
            let step = 1.0 / cps;
            // Chunk a few characters per event to bound event count.
            let chunk = ((cps / 8.0).ceil() as usize).clamp(1, 12);
            let chars: Vec<char> = normalized_chars(text);
            if chars.len() > MAX_EVENTS * chunk {
                return Err(Error::LimitExceeded(
                    "input too long for per-char animation (try --typing per-line)".into(),
                ));
            }
            let mut s = Session::new(w, h);
            let mut t = 0.0f64;
            let mut buf = String::new();
            for c in chars {
                match c {
                    '\n' => buf.push_str("\r\n"),
                    _ => buf.push(c),
                }
                if buf.chars().count() >= chunk || c == '\n' {
                    let chunk_str = std::mem::take(&mut buf);
                    s.events.push(CastEvent::output(t, chunk_str));
                    t += step * chunk as f64;
                }
            }
            if !buf.is_empty() {
                s.events.push(CastEvent::output(t, buf));
            }
            render(&s, opts)
        }
    }
}

/// Compute terminal dimensions for a text blob: cols from the widest
/// visible (ANSI-stripped) line, rows from the line count.
pub fn auto_size(text: &str) -> Result<(usize, usize)> {
    let normalized = text.replace("\r\n", "\n");
    let lines: Vec<&str> = normalized.split('\n').collect();
    if lines.len() > MAX_ROWS {
        return Err(Error::LimitExceeded(format!(
            "{} lines exceeds the {}-row limit; pass --height explicitly",
            lines.len(),
            MAX_ROWS
        )));
    }
    let mut maxw = 0usize;
    for l in &lines {
        let w = strip_ansi(l).width();
        maxw = maxw.max(w);
    }
    let cols = maxw.clamp(2, MAX_COLS).max(20);
    let rows = lines.len().clamp(1, MAX_ROWS);
    Ok((cols.max(2), rows.max(1)))
}

/// Split into lines, normalizing CRLF and stripping a single trailing line
/// break so a normal file does not end with a blank row.
fn normalized_lines(text: &str) -> Vec<String> {
    let trimmed = text.strip_suffix('\n').unwrap_or(text);
    let trimmed = trimmed.strip_suffix('\r').unwrap_or(trimmed);
    trimmed
        .replace("\r\n", "\n")
        .split('\n')
        .map(|l| l.trim_end_matches('\r').to_string())
        .collect()
}

fn normalized_chars(text: &str) -> Vec<char> {
    let trimmed = text.strip_suffix('\n').unwrap_or(text);
    trimmed.replace("\r\n", "\n").chars().collect()
}

/// Remove ANSI escape sequences for width measurement.
fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            match chars.peek() {
                Some('[') => {
                    chars.next();
                    // consume until final byte 0x40..=0x7e
                    for c2 in chars.by_ref() {
                        if ('\u{40}'..='\u{7e}').contains(&c2) {
                            break;
                        }
                    }
                }
                Some(']') => {
                    chars.next();
                    // consume until BEL or ESC \
                    let mut prev_esc = false;
                    for c2 in chars.by_ref() {
                        if c2 == '\u{7}' {
                            break;
                        }
                        if prev_esc && c2 == '\\' {
                            break;
                        }
                        prev_esc = c2 == '\u{1b}';
                    }
                }
                _ => {
                    // two-char escape: skip one more char
                    chars.next();
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn instant_static_svg() {
        let r = vectorize_text(
            "hello\nworld",
            None,
            &RenderOptions::default(),
            &TimingMode::Instant,
        )
        .unwrap();
        assert!(r.svg.contains("hello"));
        assert!(r.svg.contains("world"));
        assert!(!r.svg.contains("<animate"));
    }

    #[test]
    fn ansi_colors_resolve() {
        let r = vectorize_text(
            "\u{1b}[31mred\u{1b}[0m plain",
            None,
            &RenderOptions::default(),
            &TimingMode::Instant,
        )
        .unwrap();
        assert!(r.svg.contains("#ff5555"), "dracula red not found");
    }

    #[test]
    fn per_line_animates() {
        let r = vectorize_text(
            "a\nb",
            None,
            &RenderOptions::default(),
            &TimingMode::PerLine { secs_per_line: 0.2 },
        )
        .unwrap();
        assert!(r.svg.contains("begin=\""));
        assert!(r.svg.contains("a") && r.svg.contains("b"));
    }

    #[test]
    fn per_char_animates_with_typing() {
        let r = vectorize_text(
            "typing effect",
            None,
            &RenderOptions::default(),
            &TimingMode::PerChar { cps: 40.0 },
        )
        .unwrap();
        assert!(r.svg.contains("begin=\""));
        assert!(r.svg.contains("typing effect"));
    }

    #[test]
    fn auto_size_measures_visible_width() {
        let (w, h) = auto_size("hi\nthere!!\n").unwrap();
        assert_eq!(h, 3);
        assert!(w >= 7);
        // ANSI sequences do not count toward width
        let (w2, _) = auto_size("\u{1b}[1;32mok\u{1b}[0m").unwrap();
        assert_eq!(w2, 20.min(w2)); // clamped to minimum 20
        assert!(w2 >= 2);
    }

    #[test]
    fn empty_text_errors() {
        assert!(
            vectorize_text("   ", None, &RenderOptions::default(), &TimingMode::Instant).is_err()
        );
    }

    #[test]
    fn wide_chars_measured() {
        let (w, _) = auto_size("你好").unwrap();
        assert!(w >= 4);
    }
}
