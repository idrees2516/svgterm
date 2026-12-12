//! SVG document assembly (SMIL animations, escaping, cursor path).

use svgterm_core::cell::{Color, Style};
use svgterm_core::Theme;

use crate::tracker::Element;
use crate::{CPoint, RenderOptions};

const FONT_FAMILY: &str =
    "ui-monospace, SFMono-Regular, Menlo, Consolas, 'Liberation Mono', 'DejaVu Sans Mono', monospace";

pub(crate) fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(c),
        }
    }
    out
}

pub(crate) struct Metrics {
    pub cw: f64,
    pub lh: f64,
    pub pad: f64,
    pub bar: f64,
    pub font_size: f64,
}

pub(crate) fn metrics(opts: &RenderOptions) -> Metrics {
    Metrics {
        cw: opts.font_size * opts.char_ratio,
        lh: opts.font_size * opts.line_height,
        pad: opts.padding,
        bar: if opts.window {
            opts.font_size * 1.7
        } else {
            0.0
        },
        font_size: opts.font_size,
    }
}

/// Resolve (fg, bg) CSS colors for a style, applying inverse video and the
/// classic bold-implies-bright rule for palette colors 0-7.
pub(crate) fn colors(theme: &Theme, style: &Style) -> (String, String) {
    let mut fg = style.fg;
    let mut bg = style.bg;
    if style.inverse {
        std::mem::swap(&mut fg, &mut bg);
    }
    if style.bold {
        if let Color::Indexed(n) = fg {
            if n < 8 {
                fg = Color::Indexed(n + 8);
            }
        }
    }
    (
        theme.resolve(fg, svgterm_core::theme::Role::Fg),
        theme.resolve(bg, svgterm_core::theme::Role::Bg),
    )
}

fn anims(out: &mut String, animate: bool, born: f64, died: Option<f64>) {
    if !animate {
        return;
    }
    if born > 0.0 {
        out.push_str(&format!(
            "<animate attributeName=\"opacity\" begin=\"{:.3}s\" dur=\"0.08s\" from=\"0\" to=\"1\" fill=\"freeze\"/>",
            born
        ));
    }
    if let Some(d) = died {
        out.push_str(&format!(
            "<animate attributeName=\"opacity\" begin=\"{:.3}s\" dur=\"0.08s\" from=\"1\" to=\"0\" fill=\"freeze\"/>",
            d
        ));
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn build(
    els: &[Element],
    pts: &[CPoint],
    total: f64,
    theme: &Theme,
    opts: &RenderOptions,
    cols: usize,
    rows: usize,
    title: Option<&str>,
    animate: bool,
) -> String {
    let m = metrics(opts);
    let w = m.pad * 2.0 + cols as f64 * m.cw;
    let h = m.bar + m.pad * 2.0 + rows as f64 * m.lh;
    let mut s = String::with_capacity(els.len() * 96 + 2048);
    s.push_str(&format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w:.2}px\" height=\"{h:.2}px\" viewBox=\"0 0 {w:.2} {h:.2}\" font-family=\"{FONT_FAMILY}\">"
    ));
    if let Some(t) = title {
        s.push_str(&format!("<title>{}</title>", escape(t)));
    }
    s.push_str(&format!(
        "<desc>terminal session rendered by svgterm v{} (CPU-only, SMIL, no JavaScript)</desc>",
        env!("CARGO_PKG_VERSION")
    ));

    // Background / window chrome.
    if opts.window {
        s.push_str(&format!(
            "<rect x=\"0.5\" y=\"0.5\" width=\"{:.2}\" height=\"{:.2}\" rx=\"10\" ry=\"10\" fill=\"{}\" stroke=\"#00000055\"/>",
            w - 1.0,
            h - 1.0,
            theme.background
        ));
        let cy = m.bar * 0.5;
        for (i, c) in ["#ff5f57", "#febc2e", "#28c840"].iter().enumerate() {
            s.push_str(&format!(
                "<circle cx=\"{:.2}\" cy=\"{:.2}\" r=\"{:.2}\" fill=\"{c}\"/>",
                m.pad + 9.0 + i as f64 * 18.0,
                cy,
                m.bar * 0.18
            ));
        }
        if let Some(t) = title {
            s.push_str(&format!(
                "<text x=\"{:.2}\" y=\"{:.2}\" text-anchor=\"middle\" fill=\"{}\" font-size=\"{:.1}\" opacity=\"0.75\">{}</text>",
                w * 0.5,
                cy + m.font_size * 0.35,
                theme.foreground,
                m.font_size * 0.8,
                escape(t)
            ));
        }
    } else {
        s.push_str(&format!(
            "<rect width=\"{w:.2}\" height=\"{h:.2}\" fill=\"{}\"/>",
            theme.background
        ));
    }

    // Background rectangles (colored/inverse runs), under the text layer.
    for el in els {
        let (_fg, bg) = colors(theme, &el.style);
        if bg != theme.background {
            let x = m.pad + el.col as f64 * m.cw;
            let y = m.bar + m.pad + el.row as f64 * m.lh;
            let wd = el.cells as f64 * m.cw;
            s.push_str(&format!(
                "<rect x=\"{x:.2}\" y=\"{y:.2}\" width=\"{wd:.2}\" height=\"{lh:.2}\" fill=\"{bg}\" opacity=\"0\">",
                lh = m.lh
            ));
            anims(&mut s, animate, el.born, el.died);
            s.push_str("</rect>");
        }
    }

    // Text layer.
    for el in els {
        let (fg, _bg) = colors(theme, &el.style);
        let x = m.pad + el.col as f64 * m.cw;
        let y = m.bar + m.pad + el.row as f64 * m.lh + m.font_size * 0.85;
        let mut attrs = String::new();
        if el.style.bold {
            attrs.push_str(" font-weight=\"bold\"");
        }
        if el.style.underline {
            attrs.push_str(" text-decoration=\"underline\"");
        }
        let op = if animate && el.born > 0.0 {
            " opacity=\"0\""
        } else {
            ""
        };
        s.push_str(&format!(
            "<text x=\"{x:.2}\" y=\"{y:.2}\" fill=\"{fg}\"{attrs}{op}>"
        ));
        s.push_str(&escape(&el.text));
        anims(&mut s, animate, el.born, el.died);
        s.push_str("</text>");
    }

    // Cursor.
    if opts.show_cursor {
        emit_cursor(&mut s, pts, total, theme, opts, &m, animate);
    }

    s.push_str("</svg>");
    s
}

fn emit_cursor(
    s: &mut String,
    pts: &[CPoint],
    total: f64,
    theme: &Theme,
    opts: &RenderOptions,
    m: &Metrics,
    animate: bool,
) {
    if pts.is_empty() || pts.iter().all(|p| !p.visible) {
        return;
    }
    // Deduplicate: keep only points where position or visibility changed.
    let mut d: Vec<CPoint> = Vec::new();
    for p in pts {
        let same = match d.last() {
            Some(l) => l.x == p.x && l.y == p.y && l.visible == p.visible,
            None => false,
        };
        if !same {
            d.push(*p);
        }
    }
    if d.is_empty() {
        return;
    }
    if d[0].t > 0.0 {
        d.insert(0, CPoint { t: 0.0, ..d[0] });
    }
    let last = *d.last().expect("non-empty");
    if total > 0.0 && last.t < total {
        d.push(CPoint { t: total, ..last });
    }

    let x0 = m.pad + d[0].x as f64 * m.cw;
    let y0 = m.bar + m.pad + d[0].y as f64 * m.lh + m.lh * 0.11;
    let vis0 = if d[0].visible { "visible" } else { "hidden" };
    s.push_str(&format!(
        "<rect x=\"{x0:.2}\" y=\"{y0:.2}\" width=\"{cw:.2}\" height=\"{ch:.2}\" rx=\"1.5\" fill=\"{fill}\" visibility=\"{vis0}\">",
        cw = m.cw,
        ch = m.lh * 0.78,
        fill = theme.cursor
    ));

    let kts: Vec<String> = d
        .iter()
        .map(|p| {
            format!(
                "{:.6}",
                if total > 0.0 {
                    (p.t / total).min(1.0)
                } else {
                    0.0
                }
            )
        })
        .collect();
    if animate && d.len() > 1 {
        let xs: Vec<String> = d
            .iter()
            .map(|p| format!("{:.2}", m.pad + p.x as f64 * m.cw))
            .collect();
        let ys: Vec<String> = d
            .iter()
            .map(|p| format!("{:.2}", m.bar + m.pad + p.y as f64 * m.lh + m.lh * 0.11))
            .collect();
        s.push_str(&format!(
            "<animate attributeName=\"x\" calcMode=\"discrete\" values=\"{}\" keyTimes=\"{}\" dur=\"{:.3}s\" begin=\"0s\" fill=\"freeze\"/>",
            xs.join(";"),
            kts.join(";"),
            total
        ));
        s.push_str(&format!(
            "<animate attributeName=\"y\" calcMode=\"discrete\" values=\"{}\" keyTimes=\"{}\" dur=\"{:.3}s\" begin=\"0s\" fill=\"freeze\"/>",
            ys.join(";"),
            kts.join(";"),
            total
        ));
        let vis_changes = d.windows(2).any(|w| w[0].visible != w[1].visible);
        if vis_changes {
            let vs: Vec<&str> = d
                .iter()
                .map(|p| if p.visible { "visible" } else { "hidden" })
                .collect();
            s.push_str(&format!(
                "<animate attributeName=\"visibility\" calcMode=\"discrete\" values=\"{}\" keyTimes=\"{}\" dur=\"{:.3}s\" begin=\"0s\" fill=\"freeze\"/>",
                vs.join(";"),
                kts.join(";"),
                total
            ));
        }
    }
    if animate && opts.cursor_blink {
        s.push_str(
            "<animate attributeName=\"opacity\" calcMode=\"discrete\" values=\"1;0\" keyTimes=\"0;0.5\" dur=\"1.2s\" begin=\"0s\" repeatCount=\"indefinite\"/>",
        );
    }
    s.push_str("</rect>");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escape_all_specials() {
        assert_eq!(
            escape("<a href=\"x\">&'b'</a>"),
            "&lt;a href=&quot;x&quot;&gt;&amp;&apos;b&apos;&lt;/a&gt;"
        );
    }
}
