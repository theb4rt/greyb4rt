//! Color themes: built-in hacker themes plus user themes from
//! `~/.config/greybart/themes/*.toml`.

use anyhow::{Context, Result, bail};
use serde::Deserialize;

/// An sRGB color.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    /// Parse `#rrggbb` or `rrggbb`.
    pub fn parse(s: &str) -> Result<Self> {
        let hex = s.trim().trim_start_matches('#');
        if hex.len() != 6 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
            bail!("invalid color '{s}', expected #rrggbb");
        }
        let v = u32::from_str_radix(hex, 16)?;
        Ok(Self::new((v >> 16) as u8, (v >> 8) as u8, v as u8))
    }

    pub fn to_hex(self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
    }

    pub fn to_rgba(self, alpha: f32) -> gtk::gdk::RGBA {
        gtk::gdk::RGBA::new(
            self.r as f32 / 255.0,
            self.g as f32 / 255.0,
            self.b as f32 / 255.0,
            alpha,
        )
    }

    /// Scale toward black (used for SGR 2 "dim").
    pub fn dim(self) -> Self {
        let f = |c: u8| ((c as f32) * 0.66) as u8;
        Self::new(f(self.r), f(self.g), f(self.b))
    }
}

#[derive(Debug, Deserialize)]
struct ThemeFile {
    name: String,
    background: String,
    foreground: String,
    palette: Vec<String>,
    cursor: Option<String>,
    cursor_text: Option<String>,
    selection_background: Option<String>,
    selection_foreground: Option<String>,
    bold: Option<String>,
    titlebar: Option<String>,
    accent: Option<String>,
    split_divider: Option<String>,
    search_background: Option<String>,
    search_foreground: Option<String>,
    search_selected_background: Option<String>,
    search_selected_foreground: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Theme {
    pub name: String,
    pub background: Rgb,
    pub foreground: Rgb,
    pub palette: [Rgb; 16],
    pub cursor: Rgb,
    pub cursor_text: Rgb,
    pub selection_background: Rgb,
    pub selection_foreground: Option<Rgb>,
    /// Color for bold text in the default foreground (Ghostty's `bold-color`).
    pub bold: Option<Rgb>,
    pub titlebar: Rgb,
    pub accent: Rgb,
    pub split_divider: Rgb,
    pub search_background: Rgb,
    pub search_foreground: Rgb,
    pub search_selected_background: Rgb,
    pub search_selected_foreground: Rgb,
}

const BUILTIN: &[&str] = &[
    include_str!("../themes/violet-void.toml"),
    include_str!("../themes/matrix.toml"),
    include_str!("../themes/cyberpunk-neon.toml"),
    include_str!("../themes/blood-moon.toml"),
    include_str!("../themes/ghost-ice.toml"),
    include_str!("../themes/amber-crt.toml"),
];

pub const DEFAULT_THEME: &str = "Violet Void";

impl Theme {
    pub fn parse(src: &str) -> Result<Self> {
        let f: ThemeFile = toml::from_str(src).context("invalid theme TOML")?;
        if f.palette.len() != 16 {
            bail!("theme '{}' must define exactly 16 palette colors", f.name);
        }
        let mut palette = [Rgb::new(0, 0, 0); 16];
        for (slot, s) in palette.iter_mut().zip(&f.palette) {
            *slot = Rgb::parse(s)?;
        }
        let opt = |s: &Option<String>| -> Result<Option<Rgb>> {
            s.as_deref().map(Rgb::parse).transpose()
        };
        let background = Rgb::parse(&f.background)?;
        let foreground = Rgb::parse(&f.foreground)?;
        let accent = opt(&f.accent)?.unwrap_or(palette[5]);
        let selection_background = opt(&f.selection_background)?.unwrap_or(palette[8]);
        Ok(Self {
            name: f.name,
            background,
            foreground,
            palette,
            cursor: opt(&f.cursor)?.unwrap_or(foreground),
            cursor_text: opt(&f.cursor_text)?.unwrap_or(background),
            selection_background,
            selection_foreground: opt(&f.selection_foreground)?,
            bold: opt(&f.bold)?,
            titlebar: opt(&f.titlebar)?.unwrap_or(background),
            accent,
            split_divider: opt(&f.split_divider)?.unwrap_or(selection_background),
            search_background: opt(&f.search_background)?.unwrap_or(selection_background),
            search_foreground: opt(&f.search_foreground)?.unwrap_or(foreground),
            search_selected_background: opt(&f.search_selected_background)?.unwrap_or(accent),
            search_selected_foreground: opt(&f.search_selected_foreground)?
                .unwrap_or(background),
        })
    }

    /// Color for one of the 256 indexed colors.
    pub fn indexed(&self, idx: u8) -> Rgb {
        match idx {
            0..=15 => self.palette[idx as usize],
            16..=231 => {
                let i = idx - 16;
                let level = |v: u8| if v == 0 { 0 } else { 55 + v * 40 };
                Rgb::new(level(i / 36), level((i / 6) % 6), level(i % 6))
            }
            _ => {
                let v = 8 + (idx - 232) * 10;
                Rgb::new(v, v, v)
            }
        }
    }
}

/// All available themes: built-ins first, then user themes (a user theme with
/// the same name overrides a built-in one).
pub fn all_themes() -> Vec<Theme> {
    let mut themes: Vec<Theme> = BUILTIN
        .iter()
        .map(|src| Theme::parse(src).expect("built-in theme must parse"))
        .collect();

    if let Some(dir) = crate::config::config_dir().map(|d| d.join("themes"))
        && let Ok(entries) = std::fs::read_dir(&dir)
    {
        let mut paths: Vec<_> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "toml"))
            .collect();
        paths.sort();
        for path in paths {
            match std::fs::read_to_string(&path)
                .map_err(anyhow::Error::from)
                .and_then(|s| Theme::parse(&s))
            {
                Ok(t) => {
                    themes.retain(|x| !x.name.eq_ignore_ascii_case(&t.name));
                    themes.push(t);
                }
                Err(e) => log::warn!("skipping theme {}: {e:#}", path.display()),
            }
        }
    }
    themes
}

pub fn find_theme(name: &str) -> Theme {
    let themes = all_themes();
    themes
        .iter()
        .find(|t| t.name.eq_ignore_ascii_case(name))
        .or_else(|| themes.iter().find(|t| t.name == DEFAULT_THEME))
        .cloned()
        .expect("default theme exists")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtins_parse() {
        for src in BUILTIN {
            Theme::parse(src).unwrap();
        }
    }

    #[test]
    fn violet_void_matches_ghostty() {
        let t = Theme::parse(BUILTIN[0]).unwrap();
        assert_eq!(t.background, Rgb::parse("#07000f").unwrap());
        assert_eq!(t.foreground, Rgb::parse("#c8a0ff").unwrap());
        assert_eq!(t.palette[5], Rgb::parse("#cc00ff").unwrap());
        assert_eq!(t.cursor, Rgb::parse("#cc00ff").unwrap());
    }

    #[test]
    fn color_parse() {
        assert_eq!(Rgb::parse("#ff0080").unwrap(), Rgb::new(255, 0, 128));
        assert!(Rgb::parse("#ff00").is_err());
        assert!(Rgb::parse("zzzzzz").is_err());
    }

    #[test]
    fn indexed_cube_and_gray() {
        let t = Theme::parse(BUILTIN[0]).unwrap();
        assert_eq!(t.indexed(16), Rgb::new(0, 0, 0));
        assert_eq!(t.indexed(231), Rgb::new(255, 255, 255));
        assert_eq!(t.indexed(232), Rgb::new(8, 8, 8));
        assert_eq!(t.indexed(255), Rgb::new(238, 238, 238));
    }
}
