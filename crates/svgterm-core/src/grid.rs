//! Cell grid with style-merged run extraction.

use crate::cell::{Cell, Color, Style};
use crate::limits::{MAX_COLS, MAX_ROWS};
use unicode_width::UnicodeWidthChar;

/// A horizontally contiguous span of same-styled cells.
///
/// `cells` is the number of grid columns the run advances (2 for a run that
/// is a single double-width character).
#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    pub row: usize,
    pub col: usize,
    pub text: String,
    pub style: Style,
    pub cells: usize,
}

/// Fixed-size cell grid.
#[derive(Clone, Debug)]
pub struct Grid {
    pub width: usize,
    pub height: usize,
    pub(crate) cells: Vec<Cell>,
}

fn ch_w(ch: char) -> usize {
    match ch.width() {
        Some(2) => 2,
        _ => 1,
    }
}

impl Grid {
    /// Create a blank grid. Dimensions are clamped to [`crate::limits`].
    pub fn new(width: usize, height: usize) -> Grid {
        let width = width.clamp(2, MAX_COLS);
        let height = height.clamp(1, MAX_ROWS);
        Grid {
            width,
            height,
            cells: vec![Cell::default(); width * height],
        }
    }

    #[inline]
    pub fn cell(&self, x: usize, y: usize) -> Cell {
        if x < self.width && y < self.height {
            self.cells[y * self.width + x]
        } else {
            Cell::default()
        }
    }

    #[inline]
    pub fn set(&mut self, x: usize, y: usize, c: Cell) {
        if x < self.width && y < self.height {
            self.cells[y * self.width + x] = c;
        }
    }

    /// Fill the inclusive rectangle with default cells (clipped to bounds).
    pub fn fill_default(&mut self, x0: usize, y0: usize, x1: usize, y1: usize) {
        let y1 = y1.min(self.height.saturating_sub(1));
        let x1 = x1.min(self.width.saturating_sub(1));
        for y in y0..=y1 {
            if y >= self.height {
                break;
            }
            for x in x0..=x1 {
                if x >= self.width {
                    break;
                }
                self.cells[y * self.width + x] = Cell::default();
            }
        }
    }

    pub fn clear(&mut self) {
        for c in self.cells.iter_mut() {
            *c = Cell::default();
        }
    }

    /// Shift rows up by `n`, blanking the bottom.
    pub fn scroll_up(&mut self, n: usize) {
        let n = n.min(self.height);
        if n == 0 {
            return;
        }
        let w = self.width;
        let h = self.height;
        self.cells.copy_within(n * w..h * w, 0);
        self.fill_default(0, h - n, w - 1, h - 1);
    }

    /// Shift rows down by `n`, blanking the top.
    pub fn scroll_down(&mut self, n: usize) {
        let n = n.min(self.height);
        if n == 0 {
            return;
        }
        let w = self.width;
        let h = self.height;
        self.cells.copy_within(0..(h - n) * w, n * w);
        self.fill_default(0, 0, w - 1, n - 1);
    }

    /// Insert `n` blank lines at `at` (rows below shift down).
    pub fn insert_lines(&mut self, at: usize, n: usize) {
        if at >= self.height {
            return;
        }
        let w = self.width;
        let h = self.height;
        let n = n.min(h - at);
        if n == 0 {
            return;
        }
        self.cells.copy_within(at * w..(h - n) * w, (at + n) * w);
        self.fill_default(0, at, w - 1, at + n - 1);
    }

    /// Delete `n` lines at `at` (rows below shift up).
    pub fn delete_lines(&mut self, at: usize, n: usize) {
        if at >= self.height {
            return;
        }
        let w = self.width;
        let h = self.height;
        let n = n.min(h - at);
        if n == 0 {
            return;
        }
        self.cells.copy_within((at + n) * w..h * w, at * w);
        self.fill_default(0, h - n, w - 1, h - 1);
    }

    /// Delete `n` cells at (x, y) within the row (rest shifts left).
    pub fn delete_chars(&mut self, y: usize, x: usize, n: usize) {
        if y >= self.height || x >= self.width {
            return;
        }
        let w = self.width;
        let row = y * w;
        let n = n.min(w - x);
        self.cells.copy_within(row + x + n..row + w, row + x);
        self.fill_default(w - n, y, w - 1, y);
    }

    /// Insert `n` blank cells at (x, y) within the row (rest shifts right).
    pub fn insert_chars(&mut self, y: usize, x: usize, n: usize) {
        if y >= self.height || x >= self.width {
            return;
        }
        let w = self.width;
        let row = y * w;
        let n = n.min(w - x);
        self.cells.copy_within(row + x..row + w - n, row + x + n);
        self.fill_default(x, y, x + n - 1, y);
    }

    /// Resize preserving the top-left region.
    pub fn resize(&mut self, width: usize, height: usize) {
        let width = width.clamp(2, MAX_COLS);
        let height = height.clamp(1, MAX_ROWS);
        if width == self.width && height == self.height {
            return;
        }
        let mut next = vec![Cell::default(); width * height];
        for y in 0..self.height.min(height) {
            for x in 0..self.width.min(width) {
                next[y * width + x] = self.cells[y * self.width + x];
            }
        }
        self.width = width;
        self.height = height;
        self.cells = next;
    }

    /// Extract visible runs: consecutive same-styled cells merged into one
    /// text span. Invisible spans (default-styled whitespace) are elided and
    /// trailing invisible whitespace is trimmed; this is one of the fusion
    /// optimizations that keeps SVG output small.
    pub fn runs(&self) -> Vec<Run> {
        let mut out = Vec::new();
        for y in 0..self.height {
            let row: &[Cell] = &self.cells[y * self.width..(y + 1) * self.width];
            let mut x = 0usize;
            while x < row.len() {
                let style = row[x].style;
                let mut text = String::new();
                text.push(row[x].ch);
                let w0 = ch_w(row[x].ch);
                let mut end = x + w0;
                let mut prev_wide = w0 == 2;
                let mut z = end;
                while z < row.len() {
                    let c = row[z];
                    if c.style != style || prev_wide || ch_w(c.ch) != 1 {
                        break;
                    }
                    text.push(c.ch);
                    prev_wide = false;
                    z += 1;
                    end = z;
                }
                // Trailing whitespace is invisible unless it carries a
                // visible background, underline or inverse video.
                let visible_bg = style.bg != Color::Default || style.underline || style.inverse;
                if !visible_bg {
                    while text.ends_with(' ') {
                        text.pop();
                    }
                }
                if !text.is_empty() {
                    let invisible = !visible_bg && text.chars().all(|c| c == ' ');
                    if !invisible {
                        let cells = text.chars().map(ch_w).sum();
                        out.push(Run {
                            row: y,
                            col: x,
                            text,
                            style,
                            cells,
                        });
                    }
                }
                x = end.max(x + 1);
            }
        }
        out
    }

    /// Plain text of a row with trailing blanks trimmed (tests, debugging).
    pub fn row_text(&self, y: usize) -> String {
        if y >= self.height {
            return String::new();
        }
        let row: &[Cell] = &self.cells[y * self.width..(y + 1) * self.width];
        let s: String = row.iter().map(|c| c.ch).collect();
        s.trim_end().to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cell::Color;

    fn styled(ch: char, fg: Color) -> Cell {
        Cell {
            ch,
            style: Style {
                fg,
                ..Style::default()
            },
        }
    }

    #[test]
    fn runs_merge_same_style() {
        let mut g = Grid::new(10, 2);
        for (i, ch) in "hello".chars().enumerate() {
            g.set(
                i,
                0,
                Cell {
                    ch,
                    style: Style::default(),
                },
            );
        }
        let runs = g.runs();
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].text, "hello");
        assert_eq!(runs[0].row, 0);
        assert_eq!(runs[0].col, 0);
        assert_eq!(runs[0].cells, 5);
    }

    #[test]
    fn runs_split_on_style_change() {
        let mut g = Grid::new(10, 1);
        g.set(0, 0, Cell::default());
        g.set(1, 0, styled('a', Color::Indexed(1)));
        g.set(2, 0, styled('b', Color::Indexed(1)));
        let runs = g.runs();
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].text, "ab");
        assert_eq!(runs[0].col, 1);
    }

    #[test]
    fn runs_elide_invisible_spaces() {
        let g = Grid::new(10, 1); // all blank
        assert!(g.runs().is_empty());
    }

    #[test]
    fn runs_keep_colored_background_spaces() {
        let mut g = Grid::new(10, 1);
        for i in 0..3 {
            g.set(
                i,
                0,
                Cell {
                    ch: ' ',
                    style: Style {
                        bg: Color::Indexed(4),
                        ..Style::default()
                    },
                },
            );
        }
        let runs = g.runs();
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].text, "   ");
        assert_eq!(runs[0].cells, 3);
    }

    #[test]
    fn runs_trim_trailing_default_spaces() {
        let mut g = Grid::new(10, 1);
        for (i, ch) in "ab   ".chars().enumerate() {
            g.set(
                i,
                0,
                Cell {
                    ch,
                    style: Style::default(),
                },
            );
        }
        let runs = g.runs();
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].text, "ab");
    }

    #[test]
    fn runs_break_on_wide_char() {
        let mut g = Grid::new(10, 1);
        g.set(0, 0, Cell::default());
        g.set(1, 0, Cell::default());
        g.set(
            2,
            0,
            Cell {
                ch: '你',
                style: Style::default(),
            },
        );
        g.set(
            4,
            0,
            Cell {
                ch: 'x',
                style: Style::default(),
            },
        );
        let runs = g.runs();
        // "你" alone (2 cells) and "x"
        assert_eq!(runs.len(), 2);
        assert_eq!(runs[0].text, "你");
        assert_eq!(runs[0].cells, 2);
        assert_eq!(runs[1].text, "x");
        assert_eq!(runs[1].col, 4);
    }

    #[test]
    fn scroll_up_shifts_rows() {
        let mut g = Grid::new(5, 2);
        for (i, ch) in "row00".chars().enumerate() {
            g.set(
                i,
                0,
                Cell {
                    ch,
                    style: Style::default(),
                },
            );
        }
        for (i, ch) in "row11".chars().enumerate() {
            g.set(
                i,
                1,
                Cell {
                    ch,
                    style: Style::default(),
                },
            );
        }
        g.scroll_up(1);
        assert_eq!(g.row_text(0), "row11");
        assert_eq!(g.row_text(1), "");
    }

    #[test]
    fn resize_preserves_top_left() {
        let mut g = Grid::new(10, 3);
        g.set(
            0,
            0,
            Cell {
                ch: 'a',
                style: Style::default(),
            },
        );
        g.resize(4, 2);
        assert_eq!(g.width, 4);
        assert_eq!(g.height, 2);
        assert_eq!(g.cell(0, 0).ch, 'a');
    }
}
