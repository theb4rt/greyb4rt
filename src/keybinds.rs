//! Keybinding parsing: `"ctrl+shift+d" = "new_split:right"` (Ghostty-compatible syntax).

use anyhow::{Result, anyhow, bail};
use gtk::gdk;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dir {
    Left,
    Right,
    Up,
    Down,
}

impl Dir {
    fn parse(s: &str) -> Result<Self> {
        Ok(match s {
            "left" => Dir::Left,
            "right" => Dir::Right,
            "up" | "top" => Dir::Up,
            "down" | "bottom" => Dir::Down,
            _ => bail!("invalid direction '{s}'"),
        })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    Copy,
    Paste,
    SelectAll,
    IncreaseFont(f64),
    DecreaseFont(f64),
    ResetFont,
    ScrollPageUp,
    ScrollPageDown,
    ScrollTop,
    ScrollBottom,
    JumpToPrompt(i32),
    Search,
    ToggleFullscreen,
    ToggleMaximize,
    ToggleDecorations,
    ToggleQuickTerminal,
    NewWindow,
    NewTab,
    CloseTab,
    NextTab,
    PreviousTab,
    GotoTab(u32),
    MoveTab(i32),
    NewSplit(Dir),
    CloseSurface,
    ToggleSplitZoom,
    EqualizeSplits,
    GotoSplit(Dir),
    ResizeSplit(Dir, i32),
    ReloadConfig,
    OpenConfig,
    ToggleTransparency,
    OpacityUp,
    OpacityDown,
    ThemePicker,
    NextTheme,
    PreviousTheme,
    CommandPalette,
    ControlCenter,
    OpenSettings,
    About,
    ToggleDevPanel,
    OpenProfile,
    OpenProject,
    AiCommand,
    AiExplain,
    UndoCloseTab,
    CopyMode,
    Hints,
}

impl Action {
    pub fn parse(s: &str) -> Result<Self> {
        let (name, arg) = match s.split_once(':') {
            Some((n, a)) => (n.trim(), Some(a.trim())),
            None => (s.trim(), None),
        };
        let int = |a: Option<&str>| -> Result<i32> {
            a.ok_or_else(|| anyhow!("action '{name}' needs an argument"))?
                .parse::<i32>()
                .map_err(|e| anyhow!("action '{name}': {e}"))
        };
        Ok(match name {
            "copy_to_clipboard" | "copy" => Action::Copy,
            "paste_from_clipboard" | "paste" => Action::Paste,
            "select_all" => Action::SelectAll,
            "increase_font_size" => Action::IncreaseFont(arg.map_or(Ok(1.0), str::parse)?),
            "decrease_font_size" => Action::DecreaseFont(arg.map_or(Ok(1.0), str::parse)?),
            "reset_font_size" => Action::ResetFont,
            "scroll_page_up" => Action::ScrollPageUp,
            "scroll_page_down" => Action::ScrollPageDown,
            "scroll_to_top" => Action::ScrollTop,
            "scroll_to_bottom" => Action::ScrollBottom,
            "jump_to_prompt" => Action::JumpToPrompt(int(arg)?),
            "start_search" | "search" => Action::Search,
            "toggle_fullscreen" => Action::ToggleFullscreen,
            "toggle_maximize" => Action::ToggleMaximize,
            "toggle_window_decorations" => Action::ToggleDecorations,
            "toggle_quick_terminal" => Action::ToggleQuickTerminal,
            "new_window" => Action::NewWindow,
            "new_tab" => Action::NewTab,
            "close_tab" => Action::CloseTab,
            "next_tab" => Action::NextTab,
            "previous_tab" => Action::PreviousTab,
            "goto_tab" => Action::GotoTab(int(arg)?.max(1) as u32),
            "move_tab" => Action::MoveTab(int(arg)?),
            "new_split" => Action::NewSplit(Dir::parse(arg.unwrap_or("right"))?),
            "close_surface" => Action::CloseSurface,
            "toggle_split_zoom" => Action::ToggleSplitZoom,
            "equalize_splits" => Action::EqualizeSplits,
            "goto_split" => Action::GotoSplit(Dir::parse(arg.unwrap_or("right"))?),
            "resize_split" => {
                let a = arg.ok_or_else(|| anyhow!("resize_split needs dir,amount"))?;
                let (d, n) = a.split_once(',').unwrap_or((a, "20"));
                Action::ResizeSplit(Dir::parse(d.trim())?, n.trim().parse()?)
            }
            "reload_config" => Action::ReloadConfig,
            "open_config" => Action::OpenConfig,
            "toggle_transparency" => Action::ToggleTransparency,
            "opacity_up" => Action::OpacityUp,
            "opacity_down" => Action::OpacityDown,
            "theme_picker" => Action::ThemePicker,
            "next_theme" => Action::NextTheme,
            "previous_theme" => Action::PreviousTheme,
            "command_palette" => Action::CommandPalette,
            "control_center" => Action::ControlCenter,
            "open_settings" | "settings" => Action::OpenSettings,
            "about" => Action::About,
            "toggle_dev_panel" | "dev_panel" => Action::ToggleDevPanel,
            "open_profile" => Action::OpenProfile,
            "open_project" => Action::OpenProject,
            "ai_command" => Action::AiCommand,
            "ai_explain" => Action::AiExplain,
            "undo_close_tab" => Action::UndoCloseTab,
            "copy_mode" => Action::CopyMode,
            "hints" => Action::Hints,
            _ => bail!("unknown action '{name}'"),
        })
    }
}

/// A parsed key trigger.
#[derive(Debug, Clone, PartialEq)]
pub struct Trigger {
    pub key: gdk::Key,
    pub mods: gdk::ModifierType,
}

fn key_from_name(name: &str) -> Option<gdk::Key> {
    let canonical = match name {
        "zero" => "0",
        "one" => "1",
        "two" => "2",
        "three" => "3",
        "four" => "4",
        "five" => "5",
        "six" => "6",
        "seven" => "7",
        "eight" => "8",
        "nine" => "9",
        "backquote" | "grave" => "grave",
        "enter" | "return" => "Return",
        "esc" | "escape" => "Escape",
        "pageup" | "page_up" => "Page_Up",
        "pagedown" | "page_down" => "Page_Down",
        "backspace" => "BackSpace",
        other => other,
    };
    if let Some(k) = gdk::Key::from_name(canonical) {
        return Some(k);
    }
    // Try capitalized form: "tab" -> "Tab", "f11" -> "F11", "left" -> "Left".
    let mut cap = String::with_capacity(canonical.len());
    let mut chars = canonical.chars();
    if let Some(first) = chars.next() {
        cap.extend(first.to_uppercase());
        cap.push_str(chars.as_str());
    }
    gdk::Key::from_name(&cap)
}

impl Trigger {
    pub fn parse(s: &str) -> Result<Self> {
        let mut mods = gdk::ModifierType::empty();
        let mut key = None;
        for part in s.split('+').map(str::trim) {
            let lower = part.to_ascii_lowercase();
            match lower.as_str() {
                "ctrl" | "control" => mods |= gdk::ModifierType::CONTROL_MASK,
                "shift" => mods |= gdk::ModifierType::SHIFT_MASK,
                "alt" | "opt" => mods |= gdk::ModifierType::ALT_MASK,
                "super" | "cmd" | "logo" => mods |= gdk::ModifierType::SUPER_MASK,
                // Empty part means the key itself was '+', e.g. "ctrl++".
                "" => key = Some(gdk::Key::plus),
                _ => {
                    if key.is_some() {
                        bail!("keybinding '{s}' has more than one key");
                    }
                    key = Some(
                        key_from_name(&lower)
                            .or_else(|| key_from_name(part))
                            .ok_or_else(|| anyhow!("unknown key '{part}' in '{s}'"))?,
                    );
                }
            }
        }
        let key = key.ok_or_else(|| anyhow!("keybinding '{s}' has no key"))?;
        Ok(Self { key, mods })
    }
}

/// Default keybindings: b4rt's Ghostty bindings plus GR3YB4RT extras.
pub const DEFAULTS: &[(&str, &str)] = &[
    // Config
    ("ctrl+shift+r", "reload_config"),
    ("ctrl+shift+o", "open_config"),
    // Clipboard
    ("ctrl+shift+c", "copy_to_clipboard"),
    ("ctrl+shift+v", "paste_from_clipboard"),
    ("ctrl+shift+a", "select_all"),
    // Font size
    ("ctrl+equal", "increase_font_size:1"),
    ("ctrl+plus", "increase_font_size:1"),
    ("ctrl+minus", "decrease_font_size:1"),
    ("ctrl+zero", "reset_font_size"),
    // Scroll
    ("ctrl+shift+k", "scroll_page_up"),
    ("ctrl+shift+j", "scroll_page_down"),
    ("shift+page_up", "scroll_page_up"),
    ("shift+page_down", "scroll_page_down"),
    ("ctrl+shift+g", "scroll_to_top"),
    ("shift+end", "scroll_to_bottom"),
    ("ctrl+shift+p", "jump_to_prompt:-1"),
    ("ctrl+shift+n", "jump_to_prompt:1"),
    // Search
    ("ctrl+shift+f", "start_search"),
    // Window
    ("ctrl+shift+f11", "toggle_fullscreen"),
    ("f11", "toggle_fullscreen"),
    ("ctrl+shift+m", "toggle_maximize"),
    ("ctrl+shift+h", "toggle_window_decorations"),
    ("ctrl+shift+w", "new_window"),
    // Quick terminal (in-app; GNOME global shortcut runs `greybart --quick`)
    ("ctrl+backquote", "toggle_quick_terminal"),
    // Tabs
    ("ctrl+t", "new_tab"),
    ("ctrl+w", "close_tab"),
    ("ctrl+tab", "next_tab"),
    ("ctrl+shift+tab", "previous_tab"),
    ("ctrl+1", "goto_tab:1"),
    ("ctrl+2", "goto_tab:2"),
    ("ctrl+3", "goto_tab:3"),
    ("ctrl+4", "goto_tab:4"),
    ("ctrl+5", "goto_tab:5"),
    ("ctrl+6", "goto_tab:6"),
    ("ctrl+7", "goto_tab:7"),
    ("ctrl+8", "goto_tab:8"),
    ("ctrl+9", "goto_tab:9"),
    ("ctrl+shift+period", "move_tab:1"),
    ("ctrl+shift+comma", "move_tab:-1"),
    // Splits
    ("ctrl+shift+d", "new_split:right"),
    ("ctrl+shift+e", "new_split:down"),
    ("ctrl+shift+x", "close_surface"),
    ("ctrl+shift+z", "toggle_split_zoom"),
    ("ctrl+shift+equal", "equalize_splits"),
    ("alt+left", "goto_split:left"),
    ("alt+right", "goto_split:right"),
    ("alt+up", "goto_split:up"),
    ("alt+down", "goto_split:down"),
    ("alt+shift+left", "resize_split:left,20"),
    ("alt+shift+right", "resize_split:right,20"),
    ("alt+shift+up", "resize_split:up,20"),
    ("alt+shift+down", "resize_split:down,20"),
    // GR3YB4RT extras
    ("ctrl+shift+b", "toggle_transparency"),
    ("ctrl+alt+equal", "opacity_up"),
    ("ctrl+alt+plus", "opacity_up"),
    ("ctrl+alt+minus", "opacity_down"),
    ("ctrl+shift+t", "theme_picker"),
    ("ctrl+alt+bracketright", "next_theme"),
    ("ctrl+alt+bracketleft", "previous_theme"),
    ("ctrl+shift+space", "command_palette"),
    ("ctrl+alt+space", "control_center"),
    ("ctrl+comma", "open_settings"),
    ("ctrl+shift+l", "toggle_dev_panel"),
    ("ctrl+alt+p", "open_profile"),
    ("ctrl+alt+o", "open_project"),
    ("ctrl+alt+i", "ai_command"),
    ("ctrl+alt+e", "ai_explain"),
    ("ctrl+alt+z", "undo_close_tab"),
    ("ctrl+alt+c", "copy_mode"),
    ("ctrl+alt+h", "hints"),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_actions() {
        assert_eq!(Action::parse("new_split:right").unwrap(), Action::NewSplit(Dir::Right));
        assert_eq!(Action::parse("goto_split:top").unwrap(), Action::GotoSplit(Dir::Up));
        assert_eq!(
            Action::parse("resize_split:left,20").unwrap(),
            Action::ResizeSplit(Dir::Left, 20)
        );
        assert_eq!(Action::parse("jump_to_prompt:-1").unwrap(), Action::JumpToPrompt(-1));
        assert_eq!(Action::parse("increase_font_size:1").unwrap(), Action::IncreaseFont(1.0));
        assert_eq!(Action::parse("goto_tab:3").unwrap(), Action::GotoTab(3));
        assert!(Action::parse("explode").is_err());
    }

    #[test]
    fn parse_triggers() {
        let t = Trigger::parse("ctrl+shift+d").unwrap();
        assert_eq!(t.key, gdk::Key::d);
        assert_eq!(t.mods, gdk::ModifierType::CONTROL_MASK | gdk::ModifierType::SHIFT_MASK);
        assert_eq!(Trigger::parse("ctrl+zero").unwrap().key, gdk::Key::_0);
        assert_eq!(Trigger::parse("ctrl+backquote").unwrap().key, gdk::Key::grave);
        assert_eq!(Trigger::parse("ctrl+tab").unwrap().key, gdk::Key::Tab);
        assert_eq!(Trigger::parse("ctrl+shift+f11").unwrap().key, gdk::Key::F11);
        assert_eq!(Trigger::parse("alt+left").unwrap().key, gdk::Key::Left);
        assert_eq!(Trigger::parse("shift+page_up").unwrap().key, gdk::Key::Page_Up);
        assert!(Trigger::parse("ctrl+shift").is_err());
    }

    #[test]
    fn all_defaults_parse() {
        for (k, a) in DEFAULTS {
            Trigger::parse(k).unwrap_or_else(|e| panic!("{k}: {e}"));
            Action::parse(a).unwrap_or_else(|e| panic!("{a}: {e}"));
        }
    }
}
