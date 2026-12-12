//! Color themes and xterm 256-color resolution.

use crate::cell::Color;

/// A terminal color theme.
#[derive(Debug, Clone, Copy)]
pub struct Theme {
    pub name: &'static str,
    pub background: &'static str,
    pub foreground: &'static str,
    pub cursor: &'static str,
    /// ANSI colors 0-15 (black, red, green, yellow, blue, magenta, cyan,
    /// white, then bright variants).
    pub palette: [&'static str; 16],
}

/// Which role a color is resolved for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Fg,
    Bg,
}

/// Built-in themes (static data only; add yours via a pull request).
pub static THEMES: &[Theme] = &[
    Theme {
        name: "dracula",
        background: "#282a36",
        foreground: "#f8f8f2",
        cursor: "#f8f8f2",
        palette: [
            "#000000", "#ff5555", "#50fa7b", "#f1fa8c", "#bd93f9", "#ff79c6", "#8be9fd", "#bbbbbb",
            "#555555", "#ff5555", "#50fa7b", "#f1fa8c", "#bd93f9", "#ff79c6", "#8be9fd", "#ffffff",
        ],
    },
    Theme {
        name: "gruvbox-dark",
        background: "#282828",
        foreground: "#ebdbb2",
        cursor: "#ebdbb2",
        palette: [
            "#282828", "#cc241d", "#98971a", "#d79921", "#458588", "#b16286", "#689d6a", "#a89984",
            "#928374", "#fb4934", "#b8bb26", "#fabd2f", "#83a598", "#d3869b", "#8ec07c", "#ebdbb2",
        ],
    },
    Theme {
        name: "nord",
        background: "#2e3440",
        foreground: "#d8dee9",
        cursor: "#d8dee9",
        palette: [
            "#3b4252", "#bf616a", "#a3be8c", "#ebcb8b", "#81a1c1", "#b48ead", "#88c0d0", "#e5e9f0",
            "#4c566a", "#bf616a", "#a3be8c", "#ebcb8b", "#81a1c1", "#b48ead", "#8fbcbb", "#eceff4",
        ],
    },
    Theme {
        name: "solarized-dark",
        background: "#002b36",
        foreground: "#839496",
        cursor: "#93a1a1",
        palette: [
            "#073642", "#dc322f", "#859900", "#b58900", "#268bd2", "#d33682", "#2aa198", "#eee8d5",
            "#002b36", "#cb4b16", "#586e75", "#657b83", "#839496", "#6c71c4", "#93a1a1", "#fdf6e3",
        ],
    },
    Theme {
        name: "classic",
        background: "#300a24",
        foreground: "#ffffff",
        cursor: "#ffffff",
        palette: [
            "#000000", "#cd3131", "#0dbc79", "#e5e510", "#2472c8", "#bc3fbc", "#11a8cd", "#e5e5e5",
            "#666666", "#f14c4c", "#23d18b", "#f5f543", "#3b8eea", "#d670d6", "#29b8db", "#ffffff",
        ],
    },
    Theme {
        name: "paper",
        background: "#fdf6e3",
        foreground: "#657b83",
        cursor: "#586e75",
        palette: [
            "#073642", "#dc322f", "#859900", "#b58900", "#268bd2", "#d33682", "#2aa198", "#eee8d5",
            "#002b36", "#cb4b16", "#586e75", "#657b83", "#839496", "#6c71c4", "#93a1a1", "#fdf6e3",
        ],
    },
];

impl Theme {
    /// Resolve a cell color to a CSS hex string for the given role.
    pub fn resolve(&self, c: Color, role: Role) -> String {
        match c {
            Color::Default => match role {
                Role::Fg => self.foreground.to_string(),
                Role::Bg => self.background.to_string(),
            },
            Color::Indexed(n) => {
                let n = n as usize;
                if n < 16 {
                    self.palette[n].to_string()
                } else {
                    xterm256(n as u8)
                }
            }
            Color::Rgb(r, g, b) => format!("#{r:02x}{g:02x}{b:02x}"),
        }
    }
}

/// Look up a theme by name.
pub fn by_name(name: &str) -> Option<&'static Theme> {
    THEMES.iter().find(|t| t.name == name)
}

/// All theme names.
pub fn names() -> Vec<&'static str> {
    THEMES.iter().map(|t| t.name).collect()
}

/// All themes.
pub fn themes() -> &'static [Theme] {
    THEMES
}

/// Standard xterm 256-color table for indices 16-255.
pub fn xterm256(n: u8) -> String {
    match n {
        0..=15 => format!("#{n:02x}"), // should be resolved via palette; fallback
        16..=231 => {
            let i = (n - 16) as usize;
            let r = i / 36;
            let g = (i % 36) / 6;
            let b = i % 6;
            let lvl = [0u8, 95, 135, 175, 215, 255];
            format!("#{:02x}{:02x}{:02x}", lvl[r], lvl[g], lvl[b])
        }
        _ => {
            let v = 8 + (n - 232) * 10;
            format!("#{v:02x}{v:02x}{v:02x}")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn by_name_finds_all() {
        for name in names() {
            assert!(by_name(name).is_some(), "missing theme {name}");
        }
        assert!(by_name("nope").is_none());
    }

    #[test]
    fn palette_resolution() {
        let t = by_name("dracula").unwrap();
        assert_eq!(t.resolve(Color::Indexed(1), Role::Fg), "#ff5555");
        assert_eq!(t.resolve(Color::Default, Role::Bg), "#282a36");
        assert_eq!(t.resolve(Color::Default, Role::Fg), "#f8f8f2");
    }

    #[test]
    fn xterm256_cube_and_gray() {
        assert_eq!(xterm256(196), "#ff0000"); // cube corner
        assert_eq!(xterm256(232), "#080808"); // first gray
        assert_eq!(xterm256(255), "#eeeeee"); // last gray
    }

    #[test]
    fn rgb_passthrough() {
        let t = by_name("nord").unwrap();
        assert_eq!(t.resolve(Color::Rgb(0x12, 0x34, 0x56), Role::Fg), "#123456");
    }
}
