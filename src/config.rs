//! `~/.config/greybart/config.toml`. Defaults mirror b4rt's Ghostty setup.

use std::collections::BTreeMap;
use std::path::PathBuf;

use anyhow::{Context, Result};
use serde::Deserialize;

use crate::keybinds::{self, Action, Trigger};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum CursorStyle {
    #[default]
    Block,
    Bar,
    Underline,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// UI language: "en" (default) or "es".
    pub language: String,
    pub font_family: String,
    pub font_size: f64,
    pub theme: String,
    /// 0.0 = fully transparent, 1.0 = opaque.
    pub background_opacity: f64,
    pub padding_x: u32,
    pub padding_y: u32,
    pub cursor_style: CursorStyle,
    pub cursor_blink: bool,
    pub scrollback_lines: usize,
    /// Shell to run; defaults to `$SHELL`.
    pub shell: Option<String>,
    pub copy_on_select: bool,
    pub right_click_paste: bool,
    pub mouse_hide_while_typing: bool,
    pub mouse_scroll_multiplier: f64,
    pub bold_is_bright: bool,
    pub inherit_working_directory: bool,
    pub shell_integration: bool,
    pub notify_on_command_finish: bool,
    pub notify_after_secs: u64,
    pub confirm_paste_multiline: bool,
    /// "auto" | "vulkan" | "ngl" | "gl" | "cairo" — sets GSK_RENDERER.
    pub renderer: String,
    pub unfocused_split_opacity: f64,
    pub window_columns: u32,
    pub window_rows: u32,
    pub tabs_at_bottom: bool,
    pub quick_terminal_height: f64,
    pub quick_terminal_autohide: bool,
    /// Reopen the last windows / tabs / splits / folders on start.
    pub restore_session: bool,
    /// "auto" (overlay, shows on scroll/hover) | "never".
    pub scrollbar: String,
    /// OpenType features, comma separated: "calt=0,liga=0" turns ligatures off.
    pub font_features: String,
    /// Logo colors: a palette id ("violet-void", "matrix"…) or "theme".
    pub logo_palette: String,
    /// Also install the chosen logo as the user's dock / app icon.
    pub logo_system_icon: bool,
    pub keybinds: BTreeMap<String, String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            language: "en".into(),
            font_family: "JetBrainsMono Nerd Font".into(),
            font_size: 13.0,
            theme: crate::theme::DEFAULT_THEME.into(),
            background_opacity: 0.88,
            padding_x: 10,
            padding_y: 8,
            cursor_style: CursorStyle::Block,
            cursor_blink: true,
            scrollback_lines: 100_000,
            shell: None,
            copy_on_select: true,
            right_click_paste: true,
            mouse_hide_while_typing: true,
            mouse_scroll_multiplier: 3.0,
            bold_is_bright: false,
            inherit_working_directory: false,
            shell_integration: true,
            notify_on_command_finish: true,
            notify_after_secs: 10,
            confirm_paste_multiline: false,
            renderer: "auto".into(),
            unfocused_split_opacity: 0.7,
            window_columns: 110,
            window_rows: 30,
            tabs_at_bottom: true,
            quick_terminal_height: 0.4,
            quick_terminal_autohide: true,
            restore_session: true,
            scrollbar: "auto".into(),
            font_features: String::new(),
            logo_palette: "violet-void".into(),
            logo_system_icon: false,
            keybinds: BTreeMap::new(),
        }
    }
}

static LAST_SELF_WRITE: std::sync::Mutex<Option<std::time::Instant>> =
    std::sync::Mutex::new(None);

/// True if GR3YB4RT itself wrote config.toml in the last 2 seconds
/// (so the file watcher doesn't trigger a full reload).
pub fn recently_self_written() -> bool {
    LAST_SELF_WRITE
        .lock()
        .unwrap()
        .is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(2))
}

/// Record a write made by GR3YB4RT itself (any file under the config dir).
pub fn mark_self_write() {
    *LAST_SELF_WRITE.lock().unwrap() = Some(std::time::Instant::now());
}

pub fn config_dir() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("greybart"))
}

pub fn config_path() -> Option<PathBuf> {
    config_dir().map(|d| d.join("config.toml"))
}

pub const TEMPLATE: &str = include_str!("../data/config.example.toml");

impl Config {
    pub fn parse(src: &str) -> Result<Self> {
        let mut cfg: Config = toml::from_str(src).context("invalid config.toml")?;
        cfg.sanitize();
        Ok(cfg)
    }

    fn sanitize(&mut self) {
        self.background_opacity = self.background_opacity.clamp(0.0, 1.0);
        self.unfocused_split_opacity = self.unfocused_split_opacity.clamp(0.0, 1.0);
        self.font_size = self.font_size.clamp(4.0, 96.0);
        self.quick_terminal_height = self.quick_terminal_height.clamp(0.1, 1.0);
        self.mouse_scroll_multiplier = self.mouse_scroll_multiplier.clamp(0.1, 50.0);
    }

    /// Load the config file, creating a commented template on first run.
    /// Errors are returned alongside a usable (default) config.
    pub fn load() -> (Self, Option<String>) {
        let Some(path) = config_path() else {
            return (Self::default(), None);
        };
        if !path.exists() {
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir.join("themes"));
            }
            let _ = std::fs::write(&path, TEMPLATE);
        }
        match std::fs::read_to_string(&path) {
            Ok(src) => match Self::parse(&src) {
                Ok(c) => (c, None),
                Err(e) => (Self::default(), Some(format!("{e:#}"))),
            },
            Err(e) => (Self::default(), Some(format!("{}: {e}", path.display()))),
        }
    }

    /// Default keybinds merged with user overrides. A value of "unbind"
    /// removes a default binding. Returns bindings and a list of errors.
    pub fn keybindings(&self) -> (Vec<(Trigger, Action)>, Vec<String>) {
        let mut map: BTreeMap<String, String> = keybinds::DEFAULTS
            .iter()
            .map(|(k, a)| (normalize(k), a.to_string()))
            .collect();
        for (k, a) in &self.keybinds {
            map.insert(normalize(k), a.clone());
        }
        let mut out = Vec::new();
        let mut errors = Vec::new();
        for (k, a) in map {
            if a == "unbind" {
                continue;
            }
            match (Trigger::parse(&k), Action::parse(&a)) {
                (Ok(t), Ok(act)) => out.push((t, act)),
                (Err(e), _) | (_, Err(e)) => errors.push(format!("keybind '{k}': {e}")),
            }
        }
        (out, errors)
    }

    /// Persist a single top-level `key = value` line in config.toml,
    /// keeping the rest of the file (and its comments) intact.
    pub fn persist_value(key: &str, toml_value: &str) -> Result<()> {
        let path = config_path().context("no config dir")?;
        let src = std::fs::read_to_string(&path).unwrap_or_default();
        let line = format!("{key} = {toml_value}");
        let mut found = false;
        let mut in_table = false;
        let mut out: Vec<String> = Vec::new();
        for l in src.lines() {
            let t = l.trim_start();
            if t.starts_with('[') {
                in_table = true;
            }
            let is_key = !in_table
                && t.strip_prefix(key)
                    .is_some_and(|rest| rest.trim_start().starts_with('='));
            if is_key && !found {
                out.push(line.clone());
                found = true;
            } else {
                out.push(l.to_string());
            }
        }
        if !found {
            // Insert before the first table so it stays top-level.
            let pos = out
                .iter()
                .position(|l| l.trim_start().starts_with('['))
                .unwrap_or(out.len());
            out.insert(pos, line);
        }
        let mut text = out.join("\n");
        text.push('\n');
        *LAST_SELF_WRITE.lock().unwrap() = Some(std::time::Instant::now());
        std::fs::write(&path, text)?;
        Ok(())
    }
}

fn normalize(k: &str) -> String {
    k.trim().to_ascii_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn template_parses() {
        Config::parse(TEMPLATE).unwrap();
    }

    #[test]
    fn overrides_and_unbind() {
        let c = Config::parse(
            r#"
            background_opacity = 2.0
            [keybinds]
            "ctrl+t" = "unbind"
            "ctrl+shift+y" = "next_theme"
            "#,
        )
        .unwrap();
        assert_eq!(c.background_opacity, 1.0);
        let (binds, errs) = c.keybindings();
        assert!(errs.is_empty(), "{errs:?}");
        assert!(!binds.iter().any(|(t, _)| *t == Trigger::parse("ctrl+t").unwrap()));
        assert!(binds.iter().any(|(_, a)| *a == Action::NextTheme));
    }

    #[test]
    fn unknown_field_is_error() {
        assert!(Config::parse("fnot_size = 3").is_err());
    }
}
