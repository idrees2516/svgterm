//! Incremental VT100/xterm escape-sequence parser and terminal emulator.
//!
//! The parser is fully incremental: input can arrive in arbitrary byte
//! chunks (ttyrec records, network packets) and multi-byte UTF-8 sequences
//! and escape sequences are reassembled across [`Terminal::feed`] calls.
//!
//! Supported (documented, tested): printable + wide (CJK) characters,
//! CR/LF/BS/TAB, autowrap with pending-wrap semantics, CUU/CUD/CUF/CUB/
//! CUP/CHA/CNL/CPL/VPA, ED/EL, IL/DL/ICH/DCH/ECH, SU/SD, SGR (16/256/RGB
//! color, bold, underline, inverse), DECSET/DECRST 25 (cursor) and
//! 47/1047/1049 (alternate screen, simplified), OSC 0/2 titles,
//! save/restore cursor.
//!
//! Not supported (kept out of scope on purpose, see docs/PHASES.md):
//! scroll regions (DECSTBM), character sets, mouse reporting, DCS.

use crate::cell::{Cell, Color, Style};
use crate::grid::Grid;
use crate::limits::{MAX_COLS, MAX_PENDING, MAX_ROWS};
use unicode_width::UnicodeWidthChar;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum St {
    Ground,
    Esc,
    Csi,
    Osc,
    OscEsc,
    Charset,
}

/// A terminal: grid + cursor + parser state.
#[derive(Clone, Debug)]
pub struct Terminal {
    pub grid: Grid,
    pub cursor_x: usize,
    pub cursor_y: usize,
    pub cursor_visible: bool,
    /// Last OSC 0/2 title, if any.
    pub title: Option<String>,
    style: Style,
    saved: Option<(usize, usize, Style, bool)>,
    wrap_pending: bool,
    state: St,
    pending: Vec<u8>,
    csi_buf: Vec<u8>,
    osc_buf: Vec<u8>,
}

impl Terminal {
    pub fn new(width: usize, height: usize) -> Terminal {
        Terminal {
            grid: Grid::new(width.clamp(2, MAX_COLS), height.clamp(1, MAX_ROWS)),
            cursor_x: 0,
            cursor_y: 0,
            cursor_visible: true,
            title: None,
            style: Style::default(),
            saved: None,
            wrap_pending: false,
            state: St::Ground,
            pending: Vec::new(),
            csi_buf: Vec::new(),
            osc_buf: Vec::new(),
        }
    }

    /// Feed a chunk of raw terminal bytes. May be called repeatedly; the
    /// parser keeps incomplete sequences for the next call.
    pub fn feed(&mut self, chunk: &[u8]) {
        self.pending.extend_from_slice(chunk);
        if self.pending.len() > MAX_PENDING {
            // Safety valve: a runaway OSC/CSI would otherwise buffer
            // unbounded data. Drop everything and resync to ground.
            self.pending.clear();
            self.state = St::Ground;
            return;
        }
        self.process();
    }

    /// Resize the grid, preserving the top-left region.
    pub fn resize(&mut self, width: usize, height: usize) {
        self.grid.resize(width, height);
        self.clamp_cursor();
    }

    fn clamp_cursor(&mut self) {
        if self.cursor_x >= self.grid.width {
            self.cursor_x = self.grid.width - 1;
        }
        if self.cursor_y >= self.grid.height {
            self.cursor_y = self.grid.height - 1;
        }
    }

    fn process(&mut self) {
        let mut i = 0usize;
        loop {
            if i >= self.pending.len() {
                break;
            }
            match self.state {
                St::Ground => {
                    let b = self.pending[i];
                    if b >= 0x80 {
                        let need = utf8_len(b);
                        if i + need > self.pending.len() {
                            break; // wait for the rest of the character
                        }
                        let ch = match std::str::from_utf8(&self.pending[i..i + need]) {
                            Ok(s) => s.chars().next().unwrap_or('\u{fffd}'),
                            Err(_) => '\u{fffd}',
                        };
                        self.put_char(ch);
                        i += need;
                    } else {
                        i += 1;
                        self.ground(b);
                    }
                }
                St::Esc => {
                    let b = self.pending[i];
                    i += 1;
                    self.esc(b);
                }
                St::Csi => {
                    let b = self.pending[i];
                    if (0x40..=0x7e).contains(&b) {
                        i += 1;
                        let buf = std::mem::take(&mut self.csi_buf);
                        self.state = St::Ground;
                        self.csi_dispatch(b, &buf);
                    } else if b == 0x1b {
                        self.state = St::Esc; // reprocess ESC
                    } else if b == 0x18 || b == 0x1a {
                        i += 1;
                        self.state = St::Ground;
                    } else {
                        i += 1;
                        if self.csi_buf.len() < 64 {
                            self.csi_buf.push(b);
                        }
                    }
                }
                St::Osc => {
                    let b = self.pending[i];
                    if b == 0x07 {
                        i += 1;
                        let buf = std::mem::take(&mut self.osc_buf);
                        self.state = St::Ground;
                        self.osc_end(buf);
                    } else if b == 0x1b {
                        i += 1;
                        self.state = St::OscEsc;
                    } else {
                        i += 1;
                        if self.osc_buf.len() < 4096 {
                            self.osc_buf.push(b);
                        }
                    }
                }
                St::OscEsc => {
                    let b = self.pending[i];
                    i += 1;
                    if b == b'\\' {
                        let buf = std::mem::take(&mut self.osc_buf);
                        self.osc_end(buf);
                    }
                    self.state = St::Ground;
                }
                St::Charset => {
                    i += 1;
                    self.state = St::Ground;
                }
            }
        }
        self.pending.drain(..i);
    }

    fn ground(&mut self, b: u8) {
        match b {
            0x07 => {}
            0x08 => {
                self.wrap_pending = false;
                if self.cursor_x > 0 {
                    self.cursor_x -= 1;
                }
            }
            0x09 => {
                self.wrap_pending = false;
                let nx = (self.cursor_x / 8 + 1) * 8;
                self.cursor_x = nx.min(self.grid.width - 1);
            }
            0x0a..=0x0c => {
                self.wrap_pending = false;
                self.linefeed();
            }
            0x0d => {
                self.wrap_pending = false;
                self.cursor_x = 0;
            }
            0x1b => self.state = St::Esc,
            _ if b >= 0x20 && b != 0x7f => self.put_char(b as char),
            _ => {}
        }
    }

    fn esc(&mut self, b: u8) {
        self.state = St::Ground;
        match b {
            b'[' => {
                self.csi_buf.clear();
                self.state = St::Csi;
            }
            b']' => {
                self.osc_buf.clear();
                self.state = St::Osc;
            }
            b'(' | b')' | b'*' | b'+' | b'%' | b'#' => self.state = St::Charset,
            b'7' => {
                self.saved = Some((
                    self.cursor_x,
                    self.cursor_y,
                    self.style,
                    self.cursor_visible,
                ));
            }
            b'8' => match self.saved {
                Some((x, y, st, v)) => {
                    self.cursor_x = x;
                    self.cursor_y = y;
                    self.style = st;
                    self.cursor_visible = v;
                }
                None => {
                    self.cursor_x = 0;
                    self.cursor_y = 0;
                }
            },
            b'D' => self.linefeed(),
            b'M' => {
                if self.cursor_y == 0 {
                    self.grid.scroll_down(1);
                } else {
                    self.cursor_y -= 1;
                }
            }
            b'E' => {
                self.cursor_x = 0;
                self.linefeed();
            }
            b'c' => self.soft_reset(),
            _ => {}
        }
    }

    fn soft_reset(&mut self) {
        self.grid.clear();
        self.cursor_x = 0;
        self.cursor_y = 0;
        self.style = Style::default();
        self.cursor_visible = true;
        self.wrap_pending = false;
    }

    fn osc_end(&mut self, buf: Vec<u8>) {
        let s = String::from_utf8_lossy(&buf);
        let t = s.strip_prefix("0;").or_else(|| s.strip_prefix("2;"));
        if let Some(t) = t {
            self.title = Some(t.to_string());
        }
    }

    fn linefeed(&mut self) {
        if self.cursor_y + 1 >= self.grid.height {
            self.grid.scroll_up(1);
            self.cursor_y = self.grid.height - 1;
        } else {
            self.cursor_y += 1;
        }
    }

    fn put_char(&mut self, ch: char) {
        let cw = match ch.width() {
            Some(0) => return, // combining marks: skipped (documented)
            Some(2) => 2,
            _ => 1,
        };
        if self.wrap_pending {
            self.wrap_pending = false;
            self.cursor_x = 0;
            self.linefeed();
        }
        if self.cursor_x + cw > self.grid.width {
            self.cursor_x = 0;
            self.linefeed();
        }
        let (x, y) = (self.cursor_x, self.cursor_y);
        self.grid.set(
            x,
            y,
            Cell {
                ch,
                style: self.style,
            },
        );
        if cw == 2 && x + 1 < self.grid.width {
            self.grid.set(
                x + 1,
                y,
                Cell {
                    ch: ' ',
                    style: self.style,
                },
            );
        }
        self.cursor_x += cw;
        if self.cursor_x >= self.grid.width {
            self.wrap_pending = true;
            self.cursor_x = self.grid.width - 1;
        }
    }

    fn erase(&mut self, x0: usize, y0: usize, x1: usize, y1: usize) {
        self.grid.fill_default(x0, y0, x1, y1);
    }

    fn csi_dispatch(&mut self, final_b: u8, raw: &[u8]) {
        let private = raw.first() == Some(&b'?');
        let mut params: Vec<u32> = Vec::new();
        let mut cur: Option<u32> = None;
        for &b in raw {
            if b.is_ascii_digit() {
                cur = Some((cur.unwrap_or(0) * 10 + (b - b'0') as u32).min(9999));
            } else if b == b';' || b == b':' {
                params.push(cur.take().unwrap_or(0));
            }
        }
        params.push(cur.unwrap_or(0));

        let pn = |i: usize| -> u32 { params.get(i).copied().unwrap_or(0) };
        // Movement-style parameter: 0 or missing means "1".
        let n1 = |i: usize, d: u32| -> u32 {
            let v = pn(i);
            if v == 0 {
                d
            } else {
                v
            }
        };

        match final_b {
            b'A' => {
                self.wrap_pending = false;
                self.cursor_y = self.cursor_y.saturating_sub(n1(0, 1) as usize);
            }
            b'B' | b'e' => {
                self.wrap_pending = false;
                self.cursor_y = (self.cursor_y + n1(0, 1) as usize).min(self.grid.height - 1);
            }
            b'C' | b'a' => {
                self.wrap_pending = false;
                self.cursor_x = (self.cursor_x + n1(0, 1) as usize).min(self.grid.width - 1);
            }
            b'D' => {
                self.wrap_pending = false;
                self.cursor_x = self.cursor_x.saturating_sub(n1(0, 1) as usize);
            }
            b'E' => {
                self.wrap_pending = false;
                self.cursor_y = (self.cursor_y + n1(0, 1) as usize).min(self.grid.height - 1);
                self.cursor_x = 0;
            }
            b'F' => {
                self.wrap_pending = false;
                self.cursor_y = self.cursor_y.saturating_sub(n1(0, 1) as usize);
                self.cursor_x = 0;
            }
            b'G' | b'`' => {
                self.wrap_pending = false;
                self.cursor_x = (n1(0, 1) as usize - 1).min(self.grid.width - 1);
            }
            b'H' | b'f' => {
                self.wrap_pending = false;
                let r = (n1(0, 1) as usize - 1).min(self.grid.height - 1);
                let c = (n1(1, 1) as usize - 1).min(self.grid.width - 1);
                self.cursor_y = r;
                self.cursor_x = c;
            }
            b'd' => {
                self.wrap_pending = false;
                self.cursor_y = (n1(0, 1) as usize - 1).min(self.grid.height - 1);
            }
            b'J' => {
                let (x, y) = (self.cursor_x, self.cursor_y);
                match pn(0) {
                    0 => {
                        self.erase(x, y, self.grid.width - 1, y);
                        if y + 1 < self.grid.height {
                            self.erase(0, y + 1, self.grid.width - 1, self.grid.height - 1);
                        }
                    }
                    1 => {
                        if y > 0 {
                            self.erase(0, 0, self.grid.width - 1, y - 1);
                        }
                        self.erase(0, y, x, y);
                    }
                    _ => self.grid.clear(),
                }
            }
            b'K' => {
                let (x, y) = (self.cursor_x, self.cursor_y);
                match pn(0) {
                    0 => self.erase(x, y, self.grid.width - 1, y),
                    1 => self.erase(0, y, x, y),
                    _ => self.erase(0, y, self.grid.width - 1, y),
                }
            }
            b'L' => {
                self.wrap_pending = false;
                self.grid.insert_lines(self.cursor_y, n1(0, 1) as usize);
            }
            b'M' => {
                self.wrap_pending = false;
                self.grid.delete_lines(self.cursor_y, n1(0, 1) as usize);
            }
            b'P' => {
                self.grid
                    .delete_chars(self.cursor_y, self.cursor_x, n1(0, 1) as usize);
            }
            b'@' => {
                self.grid
                    .insert_chars(self.cursor_y, self.cursor_x, n1(0, 1) as usize);
            }
            b'X' => {
                let n = n1(0, 1) as usize;
                let x1 = (self.cursor_x + n.saturating_sub(1)).min(self.grid.width - 1);
                self.erase(self.cursor_x, self.cursor_y, x1, self.cursor_y);
            }
            b'S' => self.grid.scroll_up(n1(0, 1) as usize),
            b'T' => self.grid.scroll_down(n1(0, 1) as usize),
            b'm' => self.sgr(&params),
            b's' => {
                self.saved = Some((
                    self.cursor_x,
                    self.cursor_y,
                    self.style,
                    self.cursor_visible,
                ));
            }
            b'u' => {
                if let Some((x, y, st, v)) = self.saved {
                    self.cursor_x = x;
                    self.cursor_y = y;
                    self.style = st;
                    self.cursor_visible = v;
                }
            }
            b'h' if private => {
                for &m in &params {
                    match m {
                        25 => self.cursor_visible = true,
                        47 | 1047 | 1049 => {
                            self.saved = Some((
                                self.cursor_x,
                                self.cursor_y,
                                self.style,
                                self.cursor_visible,
                            ));
                            self.grid.clear();
                            self.cursor_x = 0;
                            self.cursor_y = 0;
                        }
                        _ => {}
                    }
                }
            }
            b'l' if private => {
                for &m in &params {
                    match m {
                        25 => self.cursor_visible = false,
                        47 | 1047 | 1049 => {
                            self.grid.clear();
                            self.cursor_x = 0;
                            self.cursor_y = 0;
                            if let Some((x, y, st, v)) = self.saved.take() {
                                self.cursor_x = x;
                                self.cursor_y = y;
                                self.style = st;
                                self.cursor_visible = v;
                            }
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }

    fn sgr(&mut self, params: &[u32]) {
        let ps: Vec<u32> = if params.is_empty() {
            vec![0]
        } else {
            params.to_vec()
        };
        let rgb = |ps: &[u32], i: usize| -> Option<Color> {
            // consumes ps[i]=38|48, ps[i+1]=2, r, g, b
            Some(Color::Rgb(
                ps.get(i + 2).copied()?.min(255) as u8,
                ps.get(i + 3).copied()?.min(255) as u8,
                ps.get(i + 4).copied()?.min(255) as u8,
            ))
        };
        let idx = |ps: &[u32], i: usize| -> Option<Color> {
            // consumes ps[i]=38|48, ps[i+1]=5, n
            Some(Color::Indexed((ps.get(i + 2).copied()? % 256) as u8))
        };
        let mut i = 0usize;
        while i < ps.len() {
            match ps[i] {
                0 => self.style = Style::default(),
                1 => self.style.bold = true,
                4 => self.style.underline = true,
                7 => self.style.inverse = true,
                22 => self.style.bold = false,
                24 => self.style.underline = false,
                27 => self.style.inverse = false,
                30..=37 => self.style.fg = Color::Indexed((ps[i] - 30) as u8),
                38 => match ps.get(i + 1).copied() {
                    Some(5) => {
                        if let Some(c) = idx(&ps, i) {
                            self.style.fg = c;
                            i += 2;
                        } else {
                            i = ps.len();
                        }
                    }
                    Some(2) => {
                        if let Some(c) = rgb(&ps, i) {
                            self.style.fg = c;
                            i += 4;
                        } else {
                            i = ps.len();
                        }
                    }
                    _ => {}
                },
                39 => self.style.fg = Color::Default,
                40..=47 => self.style.bg = Color::Indexed((ps[i] - 40) as u8),
                48 => match ps.get(i + 1).copied() {
                    Some(5) => {
                        if let Some(c) = idx(&ps, i) {
                            self.style.bg = c;
                            i += 2;
                        } else {
                            i = ps.len();
                        }
                    }
                    Some(2) => {
                        if let Some(c) = rgb(&ps, i) {
                            self.style.bg = c;
                            i += 4;
                        } else {
                            i = ps.len();
                        }
                    }
                    _ => {}
                },
                49 => self.style.bg = Color::Default,
                90..=97 => self.style.fg = Color::Indexed((ps[i] - 90 + 8) as u8),
                100..=107 => self.style.bg = Color::Indexed((ps[i] - 100 + 8) as u8),
                _ => {}
            }
            i += 1;
        }
    }
}

fn utf8_len(b: u8) -> usize {
    match b {
        0xc0..=0xdf => 2,
        0xe0..=0xef => 3,
        0xf0..=0xf7 => 4,
        _ => 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cell::Color;

    fn term(w: usize, h: usize) -> Terminal {
        Terminal::new(w, h)
    }

    #[test]
    fn plain_text() {
        let mut t = term(20, 5);
        t.feed(b"hello");
        assert_eq!(t.grid.row_text(0), "hello");
        assert_eq!(t.cursor_x, 5);
    }

    #[test]
    fn cr_lf() {
        let mut t = term(20, 5);
        t.feed(b"ab\r\ncd");
        assert_eq!(t.grid.row_text(0), "ab");
        assert_eq!(t.grid.row_text(1), "cd");
        assert_eq!((t.cursor_x, t.cursor_y), (2, 1));
    }

    #[test]
    fn backspace() {
        let mut t = term(20, 5);
        t.feed(b"abc\x08X");
        assert_eq!(t.grid.row_text(0), "abX");
    }

    #[test]
    fn tab_stops() {
        let mut t = term(40, 5);
        t.feed(b"\t");
        assert_eq!(t.cursor_x, 8);
        t.feed(b"\t");
        assert_eq!(t.cursor_x, 16);
    }

    #[test]
    fn autowrap() {
        let mut t = term(5, 3);
        t.feed(b"abcde");
        // cursor parked at last column with pending wrap
        assert_eq!(t.grid.row_text(0), "abcde");
        t.feed(b"f");
        assert_eq!(t.grid.row_text(1), "f");
    }

    #[test]
    fn autowrap_lazy_cr() {
        // exactly-width line followed by CR must not wrap
        let mut t = term(5, 3);
        t.feed(b"abcde\rX");
        assert_eq!(t.grid.row_text(0), "Xbcde");
    }

    #[test]
    fn scroll_at_bottom() {
        let mut t = term(10, 2);
        t.feed(b"one\r\ntwo\r\nthree");
        assert_eq!(t.grid.row_text(0), "two");
        assert_eq!(t.grid.row_text(1), "three");
    }

    #[test]
    fn sgr_colors() {
        let mut t = term(20, 5);
        t.feed(b"\x1b[31mred\x1b[0m \x1b[38;5;196mc\x1b[0m \x1b[38;2;1;2;3md");
        assert_eq!(t.grid.cell(0, 0).style.fg, Color::Indexed(1));
        assert_eq!(t.grid.cell(4, 0).style.fg, Color::Indexed(196));
        assert_eq!(t.grid.cell(6, 0).style.fg, Color::Rgb(1, 2, 3));
        assert_eq!(t.grid.cell(3, 0).style.fg, Color::Default);
    }

    #[test]
    fn sgr_bold_underline_inverse() {
        let mut t = term(20, 5);
        t.feed(b"\x1b[1;4;7mx\x1b[27;24;22my");
        assert!(t.grid.cell(0, 0).style.bold);
        assert!(t.grid.cell(0, 0).style.underline);
        assert!(t.grid.cell(0, 0).style.inverse);
        assert!(!t.grid.cell(1, 0).style.bold);
        assert!(!t.grid.cell(1, 0).style.underline);
        assert!(!t.grid.cell(1, 0).style.inverse);
    }

    #[test]
    fn cup_and_text() {
        let mut t = term(20, 5);
        t.feed(b"\x1b[3;5Hok");
        assert_eq!(t.grid.row_text(2), "    ok");
    }

    #[test]
    fn ed_clear_all() {
        let mut t = term(20, 5);
        t.feed(b"junk");
        t.feed(b"\x1b[2J");
        assert_eq!(t.grid.row_text(0), "");
    }

    #[test]
    fn el_clear_to_end() {
        let mut t = term(20, 3);
        t.feed(b"abcdef\x1b[1;1H\x1b[0K");
        // cursor home then clear from col 0 to end of line
        assert_eq!(t.grid.row_text(0), "");
    }

    #[test]
    fn ich_dch() {
        let mut t = term(10, 2);
        t.feed(b"abcdef");
        t.feed(b"\x1b[1;1H\x1b[2P"); // delete 2 chars at col 0
        assert_eq!(t.grid.row_text(0), "cdef");
        t.feed(b"\x1b[2@"); // insert 2 blanks at cursor (col 0)
        assert_eq!(t.grid.row_text(0), "  cdef");
    }

    #[test]
    fn cursor_visibility() {
        let mut t = term(20, 5);
        t.feed(b"\x1b[?25l");
        assert!(!t.cursor_visible);
        t.feed(b"\x1b[?25h");
        assert!(t.cursor_visible);
    }

    #[test]
    fn alt_screen_clears() {
        let mut t = term(20, 5);
        t.feed(b"before\x1b[?1049hinside");
        assert_eq!(t.grid.row_text(0), "inside");
        t.feed(b"\x1b[?1049l");
        assert_eq!(t.grid.row_text(0), "");
    }

    #[test]
    fn wide_chars_advance_two() {
        let mut t = term(20, 5);
        t.feed("你好".as_bytes());
        assert_eq!(t.grid.cell(0, 0).ch, '你');
        assert_eq!(t.grid.cell(2, 0).ch, '好');
        assert_eq!(t.cursor_x, 4);
    }

    #[test]
    fn utf8_split_across_feeds() {
        let mut t = term(20, 5);
        t.feed(&"你".as_bytes()[..1]);
        t.feed(&"你".as_bytes()[1..]);
        assert_eq!(t.grid.cell(0, 0).ch, '你');
    }

    #[test]
    fn csi_split_across_feeds() {
        let mut t = term(20, 5);
        t.feed(b"\x1b[3");
        t.feed(b";4Hx");
        assert_eq!(t.grid.cell(3, 2).ch, 'x');
    }

    #[test]
    fn osc_title() {
        let mut t = term(20, 5);
        t.feed(b"\x1b]0;my title\x07");
        assert_eq!(t.title.as_deref(), Some("my title"));
        t.feed(b"\x1b]2;other\x1b\\");
        assert_eq!(t.title.as_deref(), Some("other"));
    }

    #[test]
    fn resize_keeps_content() {
        let mut t = term(20, 5);
        t.feed(b"hello");
        t.resize(10, 3);
        assert_eq!(t.grid.cell(0, 0).ch, 'h');
        assert_eq!(t.cursor_x, 5);
    }

    #[test]
    fn reverse_index_scrolls_down() {
        let mut t = term(10, 3);
        t.feed(b"a\r\nb\r\nc");
        t.feed(b"\x1bM"); // cursor at bottom-left? cursor at (1,2); ESC M moves up
        assert_eq!(t.cursor_y, 1);
        t.feed(b"\x1b[1;1H\x1bM"); // at top: scroll down
        assert_eq!(t.grid.row_text(1), "a");
    }

    #[test]
    fn save_restore_cursor() {
        let mut t = term(20, 5);
        t.feed(b"abc\x1b7xyz");
        t.feed(b"\x1b8!"); // restore cursor to col 3, overwrite 'x'
        assert_eq!(t.grid.row_text(0), "abc!yz");
        assert_eq!(t.cursor_x, 4);
    }
}
