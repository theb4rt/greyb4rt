//! The GR3YB4RT logo: a grey hat (grey hat hacker / Greys) over a beard of
//! code lines (greybeard). Drawn from an SVG template in one of several
//! hacker palettes; the in-app logo can follow the theme, and the user may
//! also install the chosen colors as their system (dock) icon.

use gtk::prelude::*;
use gtk::{gdk, gio, glib};

use crate::state::state;

pub struct Palette {
    pub id: &'static str,
    pub name: &'static str,
    /// Hat band (top, bottom).
    band: (&'static str, &'static str),
    /// Beard gradient stops (top → bottom).
    beard: (&'static str, &'static str),
    /// Icon rim (start, end).
    rim: (&'static str, &'static str),
}

pub const DEFAULT: &str = "violet-void";
/// Config value meaning "use the palette that matches the current theme".
pub const FOLLOW_THEME: &str = "theme";

pub const PALETTES: &[Palette] = &[
    Palette { id: "violet-void", name: "Violet Void", band: ("#7a1fd6", "#4b0a8f"), beard: ("#ee44ff", "#00ccff"), rim: ("#ee44ff", "#00ccff") },
    Palette { id: "matrix", name: "Matrix", band: ("#0f8a3c", "#05501f"), beard: ("#b6ffb0", "#00ff41"), rim: ("#00ff41", "#0f8a3c") },
    Palette { id: "green-cyan", name: "Green → Cyan", band: ("#0f8a3c", "#05501f"), beard: ("#00ff41", "#00ccff"), rim: ("#00ff41", "#00ccff") },
    Palette { id: "toxic", name: "Toxic", band: ("#0f8a3c", "#05501f"), beard: ("#00ff41", "#cc00ff"), rim: ("#00ff41", "#cc00ff") },
    Palette { id: "cyberpunk", name: "Cyberpunk", band: ("#b8860b", "#6b4e00"), beard: ("#fcee0a", "#00f0ff"), rim: ("#fcee0a", "#00f0ff") },
    Palette { id: "red-team", name: "Red team", band: ("#8b0000", "#4a0000"), beard: ("#ff3b3b", "#5a0000"), rim: ("#ff3b3b", "#5a0000") },
    Palette { id: "blue-team", name: "Blue team", band: ("#1e5aa8", "#0c2f5e"), beard: ("#e0f7ff", "#00aaff"), rim: ("#e0f7ff", "#00aaff") },
    Palette { id: "amber-crt", name: "Amber CRT", band: ("#a85a00", "#5c3100"), beard: ("#ffd27a", "#ff8c00"), rim: ("#ffb000", "#ff6a00") },
    Palette { id: "synthwave", name: "Synthwave", band: ("#b0127a", "#5c0640"), beard: ("#ff2e88", "#00f0ff"), rim: ("#ff2e88", "#00f0ff") },
];

pub fn palette(id: &str) -> &'static Palette {
    PALETTES.iter().find(|p| p.id == id).unwrap_or(&PALETTES[0])
}

/// Palette for a theme name (custom themes get the default).
pub fn palette_for_theme(theme: &str) -> &'static Palette {
    palette(match theme {
        "Matrix" => "matrix",
        "Cyberpunk Neon" => "cyberpunk",
        "Blood Moon" => "red-team",
        "Ghost Ice" => "blue-team",
        "Amber CRT" => "amber-crt",
        _ => DEFAULT,
    })
}

/// The palette currently in effect (config `logo_palette`).
pub fn current() -> &'static Palette {
    let choice = state().config.borrow().logo_palette.clone();
    if choice == FOLLOW_THEME {
        palette_for_theme(&state().theme.borrow().name)
    } else {
        palette(&choice)
    }
}

/// Beard: 8 code lines, longest in the middle.
const BEARD: [(u32, u32); 8] = [(40, 94), (47, 104), (54, 110), (61, 114), (68, 114), (75, 110), (82, 104), (89, 94)];

/// The logo as SVG. `tile` = with the rounded dark background (app icon);
/// without it, just the hat and beard (header button), slightly enlarged.
pub fn svg(p: &Palette, tile: bool) -> String {
    let mut s = String::with_capacity(4096);
    s.push_str(r#"<svg xmlns="http://www.w3.org/2000/svg" width="128" height="128" viewBox="0 0 128 128"><defs>"#);
    s.push_str(r##"<linearGradient id="bg" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#1a1426"/><stop offset="1" stop-color="#07050c"/></linearGradient>"##);
    s.push_str(&format!(
        r##"<linearGradient id="rim" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="{}"/><stop offset="0.55" stop-color="#9aa0b5"/><stop offset="1" stop-color="{}"/></linearGradient>"##,
        p.rim.0, p.rim.1
    ));
    s.push_str(r##"<linearGradient id="grey" gradientUnits="userSpaceOnUse" x1="0" y1="21" x2="0" y2="74"><stop offset="0" stop-color="#eef0f6"/><stop offset="1" stop-color="#7d8296"/></linearGradient>"##);
    s.push_str(&format!(
        r#"<linearGradient id="band" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="{}"/><stop offset="1" stop-color="{}"/></linearGradient>"#,
        p.band.0, p.band.1
    ));
    s.push_str(&format!(
        r#"<linearGradient id="beard" gradientUnits="userSpaceOnUse" x1="0" y1="74" x2="0" y2="112"><stop offset="0" stop-color="{}"/><stop offset="1" stop-color="{}"/></linearGradient>"#,
        p.beard.0, p.beard.1
    ));
    s.push_str("</defs>");
    if tile {
        s.push_str(r#"<rect x="8" y="8" width="112" height="112" rx="26" fill="url(#bg)"/>"#);
        s.push_str(r#"<rect x="9" y="9" width="110" height="110" rx="25" fill="none" stroke="url(#rim)" stroke-width="2"/>"#);
        s.push_str("<g>");
    } else {
        // Fill the square: hat + beard span y≈15..114, x 12..116.
        s.push_str(r#"<g transform="translate(64,64) scale(1.18) translate(-64,-64)">"#);
    }
    s.push_str(r#"<g transform="translate(0,-6)">"#);
    s.push_str(r#"<path d="M42 60 L46 33 Q64 21 82 33 L86 60 Z" fill="url(#grey)"/>"#);
    s.push_str(r##"<path d="M51 32 Q64 42 77 32" fill="none" stroke="#5d6275" stroke-width="3" stroke-linecap="round"/>"##);
    s.push_str(r#"<rect x="43.4" y="49" width="41.2" height="8" fill="url(#band)"/>"#);
    s.push_str(r#"<path d="M12 61 Q64 50 116 61 Q110 72 64 74 Q18 72 12 61 Z" fill="url(#grey)"/>"#);
    s.push_str("</g>");
    for (x, y2) in BEARD {
        s.push_str(&format!(
            r#"<line x1="{x}" y1="76" x2="{x}" y2="{y2}" stroke="url(#beard)" stroke-width="4.5" stroke-linecap="round"/>"#
        ));
    }
    s.push_str("</g></svg>\n");
    s
}

/// Symbolic (monochrome) variant for GNOME's symbolic icon slots.
#[cfg(test)]
pub fn symbolic_svg() -> String {
    let mut s = String::from(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 128 128"><g fill="#241f31" stroke="#241f31">"##,
    );
    s.push_str(r#"<g transform="translate(64,64) scale(1.18) translate(-64,-64)"><g transform="translate(0,-6)" stroke="none">"#);
    s.push_str(r#"<path d="M42 60 L46 33 Q64 21 82 33 L86 60 Z"/><path d="M12 61 Q64 50 116 61 Q110 72 64 74 Q18 72 12 61 Z"/></g>"#);
    for (x, y2) in BEARD {
        s.push_str(&format!(r#"<line x1="{x}" y1="76" x2="{x}" y2="{y2}" stroke-width="5" stroke-linecap="round"/>"#));
    }
    s.push_str("</g></g></svg>\n");
    s
}

/// Rasterize an SVG to a texture of `size`×`size` pixels.
pub fn texture(svg: &str, size: i32) -> Option<gdk::Texture> {
    let stream = gio::MemoryInputStream::from_bytes(&glib::Bytes::from(svg.as_bytes()));
    let pb = gtk::gdk_pixbuf::Pixbuf::from_stream_at_scale(&stream, size, size, true, gio::Cancellable::NONE).ok()?;
    let pb = if pb.has_alpha() { pb } else { pb.add_alpha(false, 0, 0, 0).ok()? };
    let bytes = pb.read_pixel_bytes();
    let tex = gdk::MemoryTexture::new(
        pb.width(),
        pb.height(),
        gdk::MemoryFormat::R8g8b8a8,
        &bytes,
        pb.rowstride() as usize,
    );
    Some(tex.upcast())
}

/// The header-button logo (hat + beard, no tile), crisp up to 3× scale.
pub fn header_texture() -> Option<gdk::Texture> {
    texture(&svg(current(), false), 96)
}

// ── System (dock) icon ───────────────────────────────────────────────────

const USER_ICON_MARK: &str = "<!-- greyb4rt: user-selected logo -->";

fn user_icon_path() -> std::path::PathBuf {
    glib::user_data_dir()
        .join("icons/hicolor/scalable/apps")
        .join(format!("{}.svg", crate::APP_ID))
}

/// Install (or remove) the chosen palette as the user's app icon. GNOME
/// prefers `~/.local/share/icons` over the system copy; it may only show the
/// change after its icon cache refreshes (or after logging out and in).
pub fn sync_system_icon() {
    let enabled = state().config.borrow().logo_system_icon;
    let palette = current();
    let path = user_icon_path();
    let ours = std::fs::read_to_string(&path).is_ok_and(|s| s.contains(USER_ICON_MARK));
    if !enabled {
        // Only remove a file we wrote ourselves.
        if ours {
            let _ = std::fs::remove_file(&path);
            touch_icon_dir();
        }
        return;
    }
    if path.exists() && !ours {
        log::warn!("not replacing {}: it was not created by GR3YB4RT", path.display());
        return;
    }
    let content = svg(palette, true).replacen("<defs>", &format!("{USER_ICON_MARK}<defs>"), 1);
    if std::fs::read_to_string(&path).ok().as_deref() == Some(content.as_str()) {
        return;
    }
    if let Some(dir) = path.parent()
        && std::fs::create_dir_all(dir).is_ok()
        && std::fs::write(&path, content).is_ok()
    {
        touch_icon_dir();
    }
}

/// Bump the hicolor dir mtime so icon caches notice the change.
fn touch_icon_dir() {
    let dir = glib::user_data_dir().join("icons/hicolor");
    if let Ok(f) = std::fs::File::open(&dir) {
        let _ = f.set_modified(std::time::SystemTime::now());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ICON: &str = "data/icons/hicolor/scalable/apps/dev.b4rt.Greyb4rt.svg";
    const SYMBOLIC: &str = "data/icons/hicolor/symbolic/apps/dev.b4rt.Greyb4rt-symbolic.svg";

    #[test]
    fn palettes_and_theme_mapping() {
        assert_eq!(palette("nope").id, DEFAULT);
        assert_eq!(palette_for_theme("Matrix").id, "matrix");
        assert_eq!(palette_for_theme("My custom").id, DEFAULT);
        let mut ids: Vec<_> = PALETTES.iter().map(|p| p.id).collect();
        ids.dedup();
        assert_eq!(ids.len(), PALETTES.len());
        for p in PALETTES {
            let s = svg(p, true);
            assert!(s.contains(p.beard.0) && s.contains(p.band.1) && s.ends_with("</svg>\n"));
        }
    }

    /// The shipped icons are generated from the template.
    #[test]
    fn shipped_icons_match_template() {
        let dir = env!("CARGO_MANIFEST_DIR");
        assert_eq!(std::fs::read_to_string(format!("{dir}/{ICON}")).unwrap(), svg(palette(DEFAULT), true));
        assert_eq!(std::fs::read_to_string(format!("{dir}/{SYMBOLIC}")).unwrap(), symbolic_svg());
    }

    /// `cargo test -- --ignored regenerate_icons` rewrites data/icons.
    #[test]
    #[ignore]
    fn regenerate_icons() {
        let dir = env!("CARGO_MANIFEST_DIR");
        std::fs::write(format!("{dir}/{ICON}"), svg(palette(DEFAULT), true)).unwrap();
        std::fs::write(format!("{dir}/{SYMBOLIC}"), symbolic_svg()).unwrap();
    }
}
