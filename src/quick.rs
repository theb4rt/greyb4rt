//! Quick (drop-down) terminal.
//!
//! GNOME/Mutter has no layer-shell, so a Wayland client cannot place itself
//! at the top edge. The quick terminal is a wide, undecorated window that is
//! toggled by `greyb4rt --quick` (routed to the running instance over D-Bus)
//! and hides itself when it loses focus. `--install-quick-shortcut`
//! registers a GNOME custom keybinding that runs `greyb4rt --quick`.

use adw::prelude::*;
use anyhow::{Context, Result, bail};
use gtk::{gdk, gio};

use crate::state::state;
use crate::terminal::LaunchOptions;
use crate::window::{Window, quick_window};

pub fn toggle(app: &adw::Application) {
    if let Some(w) = quick_window() {
        if w.win.is_visible() && w.win.is_active() {
            w.win.set_visible(false);
        } else {
            w.win.present();
        }
        return;
    }
    let w = Window::new(app, LaunchOptions::default(), true);
    let ratio = state().config.borrow().quick_terminal_height;
    if let Some(mon) = gdk::Display::default()
        .and_then(|d| d.monitors().item(0))
        .and_downcast::<gdk::Monitor>()
    {
        let geo = mon.geometry();
        w.win.set_default_size(geo.width(), (geo.height() as f64 * ratio) as i32);
    } else {
        w.win.set_default_size(1600, 450);
    }
    w.win.present();
}

const MEDIA_KEYS: &str = "org.gnome.settings-daemon.plugins.media-keys";
const CUSTOM: &str = "org.gnome.settings-daemon.plugins.media-keys.custom-keybinding";
const PATH: &str = "/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/greyb4rt-quick/";

/// Register `<Control>grave` → `greyb4rt --quick` as a GNOME custom shortcut.
pub fn install_gnome_shortcut(binding: &str) -> Result<()> {
    let source = gio::SettingsSchemaSource::default().context("no GSettings schemas")?;
    if source.lookup(MEDIA_KEYS, true).is_none() || source.lookup(CUSTOM, true).is_none() {
        bail!("GNOME settings-daemon schemas not found (is this GNOME?)");
    }
    let exe = std::env::current_exe().context("cannot locate greyb4rt binary")?;
    let command = format!("{} --quick", exe.display());

    let media = gio::Settings::new(MEDIA_KEYS);
    let mut paths: Vec<String> =
        media.strv("custom-keybindings").iter().map(|s| s.to_string()).collect();
    if !paths.iter().any(|p| p == PATH) {
        paths.push(PATH.to_string());
        let refs: Vec<&str> = paths.iter().map(String::as_str).collect();
        media.set_strv("custom-keybindings", refs.as_slice())?;
    }
    let custom = gio::Settings::with_path(CUSTOM, PATH);
    custom.set_string("name", "GR3YB4RT Quick Terminal")?;
    custom.set_string("command", &command)?;
    custom.set_string("binding", binding)?;
    gio::Settings::sync();
    println!("Shortcut installed: {binding} → {command}");
    Ok(())
}
