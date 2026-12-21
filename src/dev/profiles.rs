//! Launch profiles: named command + environment + color (e.g. two Claude
//! accounts that must never be mixed up).

use std::path::{Path, PathBuf};
use std::rc::Rc;

use adw::prelude::*;
use gtk::{gdk, glib};

use super::store::{self, Profile};
use crate::i18n::{tr, trf};
use crate::keybinds::Dir;
use crate::terminal::{LaunchOptions, TerminalWidget};
use crate::window::Window;

/// Where to open a profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    Tab,
    Split(Dir),
}

const PALETTE: &[&str] = &["#b46cff", "#ff8c1a", "#00d1a0", "#3fa9ff", "#ff4f7b", "#f0c000"];

/// Extra places where user-installed CLIs live (GNOME may not have them in PATH).
fn extra_bin_dirs(home: &Path) -> Vec<PathBuf> {
    [".local/bin", ".local/share/pnpm", ".cargo/bin", ".bun/bin", ".npm-global/bin", ".deno/bin"]
        .iter()
        .map(|d| home.join(d))
        .collect()
}

pub fn find_in_path(name: &str) -> Option<PathBuf> {
    let home = dirs::home_dir().unwrap_or_default();
    let mut dirs: Vec<PathBuf> =
        std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
    dirs.extend(extra_bin_dirs(&home));
    dirs.into_iter().map(|d| d.join(name)).find(|p| p.is_file())
}

/// Auto-detect profiles for this machine.
pub fn detect() -> Vec<Profile> {
    let home = dirs::home_dir().unwrap_or_default();
    detect_in(&home, &|n| find_in_path(n).is_some())
}

pub fn detect_in(home: &Path, has: &dyn Fn(&str) -> bool) -> Vec<Profile> {
    let mut out = vec![Profile {
        name: "Shell".into(),
        color: "#8a8aa0".into(),
        icon: "\u{f489}".into(),
        ..Default::default()
    }];
    let mut colors = PALETTE.iter().cycle();
    if has("claude") {
        if home.join(".claude").is_dir() || home.join(".claude.json").is_file() {
            out.push(Profile {
                name: "Claude · Personal".into(),
                command: "claude".into(),
                // The default account: make sure an inherited override is gone.
                env_unset: vec!["CLAUDE_CONFIG_DIR".into()],
                color: colors.next().unwrap().to_string(),
                icon: "\u{f06a9}".into(),
                ..Default::default()
            });
        }
        let mut extra: Vec<PathBuf> = std::fs::read_dir(home)
            .map(|rd| {
                rd.filter_map(|e| e.ok())
                    .map(|e| e.path())
                    .filter(|p| {
                        p.is_dir()
                            && p.file_name()
                                .and_then(|n| n.to_str())
                                .is_some_and(|n| n.starts_with(".claude-") && n.len() > 8)
                            && ["settings.json", ".claude.json", "projects", "history.jsonl"]
                                .iter()
                                .any(|f| p.join(f).exists())
                    })
                    .collect()
            })
            .unwrap_or_default();
        extra.sort();
        for dir in extra {
            let suffix = dir.file_name().and_then(|n| n.to_str()).unwrap_or("")[8..].to_string();
            let mut label = suffix.clone();
            if let Some(f) = label.get_mut(0..1) {
                f.make_ascii_uppercase();
            }
            out.push(Profile {
                name: format!("Claude · {label}"),
                command: "claude".into(),
                env: [("CLAUDE_CONFIG_DIR".to_string(), store::contract(&dir))].into(),
                color: colors.next().unwrap().to_string(),
                icon: "\u{f06a9}".into(),
                ..Default::default()
            });
        }
    }
    for (bin, name, icon) in [
        ("codex", "Codex", "\u{f0e7}"),
        ("gemini", "Gemini", "\u{f0e7}"),
        ("aider", "Aider", "\u{f0e7}"),
        ("opencode", "OpenCode", "\u{f0e7}"),
    ] {
        if has(bin) {
            out.push(Profile {
                name: name.into(),
                command: bin.into(),
                color: colors.next().unwrap().to_string(),
                icon: icon.into(),
                ..Default::default()
            });
        }
    }
    out
}

pub fn find(name: &str) -> Option<Profile> {
    store::get().profiles.into_iter().find(|p| p.name == name)
}

/// Short label for tab titles: "Claude · Work" -> "Work".
pub fn short_name(name: &str) -> &str {
    name.rsplit('·').next().map(str::trim).unwrap_or(name)
}

pub fn to_launch(p: &Profile, cwd: Option<PathBuf>) -> LaunchOptions {
    let env = p.env.iter().map(|(k, v)| (k.clone(), store::expand(v).display().to_string())).collect();
    LaunchOptions {
        working_directory: p.cwd.as_deref().map(store::expand).or(cwd),
        command: None,
        env,
        env_unset: p.env_unset.clone(),
        profile: Some(p.name.clone()),
        initial_input: (!p.command.trim().is_empty()).then(|| p.command.clone()),
    }
}

/// Open a profile next to the current terminal (its cwd is inherited).
pub fn open(win: &Rc<Window>, name: &str, place: Place) {
    let Some(p) = find(name) else {
        win.toast(&trf("Profile not found: {}", &[&name]));
        return;
    };
    let cwd = win.current_terminal().and_then(|t| t.cwd());
    let launch = to_launch(&p, cwd);
    match place {
        Place::Tab => win.new_tab(launch),
        Place::Split(d) => win.split_current(d, launch),
    }
}

pub fn parse_color(s: &str) -> gdk::RGBA {
    gdk::RGBA::parse(s).unwrap_or(gdk::RGBA::new(0.8, 0.0, 1.0, 1.0))
}

/// Thin colored bar on top of a pane launched from a profile.
pub fn decorate_pane(overlay: &gtk::Overlay, launch: &LaunchOptions) {
    let Some(name) = launch.profile.clone() else { return };
    if find(&name).is_some_and(|p| p.name == "Shell") {
        return;
    }
    let bar = gtk::DrawingArea::new();
    bar.set_content_height(2);
    bar.set_valign(gtk::Align::Start);
    bar.set_hexpand(true);
    bar.set_can_target(false);
    bar.set_draw_func(move |_, cr, w, h| {
        let c = find(&name).map(|p| parse_color(&p.color)).unwrap_or(parse_color(""));
        cr.set_source_rgba(c.red() as f64, c.green() as f64, c.blue() as f64, 0.95);
        cr.rectangle(0.0, 0.0, w as f64, h as f64);
        let _ = cr.fill();
    });
    overlay.add_overlay(&bar);
}

/// Prefix for tab titles of profile panes.
pub fn title_prefix(t: &TerminalWidget) -> Option<String> {
    let name = t.profile()?;
    let p = find(&name)?;
    (p.name != "Shell").then(|| format!("{} {} · ", p.icon, short_name(&p.name)))
}

// ── Panel page ──────────────────────────────────────────────────────────

pub fn page(win: &Rc<Window>) -> gtk::Widget {
    let root = gtk::Box::new(gtk::Orientation::Vertical, 8);
    let list = gtk::Box::new(gtk::Orientation::Vertical, 8);
    let fill = {
        let list = list.clone();
        let win = Rc::downgrade(win);
        Rc::new(move || {
            while let Some(c) = list.first_child() {
                list.remove(&c);
            }
            let Some(w) = win.upgrade() else { return };
            for p in store::get().profiles {
                list.append(&card(&w, &p));
            }
        })
    };
    fill();
    super::on_changed({
        let fill = fill.clone();
        move || fill()
    });

    let add = gtk::Button::with_label(tr("New profile"));
    add.add_css_class("greybart-dev-action");
    let w = Rc::downgrade(win);
    add.connect_clicked(move |_| {
        if let Some(w) = w.upgrade() {
            edit_dialog(&w, None);
        }
    });
    let redetect = gtk::Button::with_label(tr("Detect"));
    redetect.add_css_class("greybart-dev-action");
    redetect.set_tooltip_text(Some(tr("Add profiles found on this machine")));
    let w = Rc::downgrade(win);
    redetect.connect_clicked(move |_| {
        let found = detect();
        let mut added = 0;
        store::update(|c| {
            for p in found {
                if !c.profiles.iter().any(|x| x.name == p.name) {
                    c.profiles.push(p);
                    added += 1;
                }
            }
        });
        super::notify_changed();
        if let Some(w) = w.upgrade() {
            w.toast(&trf("{} new profiles", &[&added]));
        }
    });
    let actions = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    actions.set_homogeneous(true);
    actions.append(&add);
    actions.append(&redetect);

    root.append(&super::scrolled(&list));
    root.append(&actions);
    root.upcast()
}

fn card(win: &Rc<Window>, p: &Profile) -> gtk::Widget {
    let card = gtk::Box::new(gtk::Orientation::Vertical, 6);
    card.add_css_class("greybart-dev-card");

    let head = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    let dot = gtk::DrawingArea::new();
    dot.set_content_width(12);
    dot.set_content_height(12);
    dot.set_valign(gtk::Align::Center);
    let color = parse_color(&p.color);
    dot.set_draw_func(move |_, cr, w, h| {
        cr.set_source_rgba(color.red() as f64, color.green() as f64, color.blue() as f64, 1.0);
        cr.arc(w as f64 / 2.0, h as f64 / 2.0, w.min(h) as f64 / 2.0, 0.0, std::f64::consts::TAU);
        let _ = cr.fill();
    });
    let titles = gtk::Box::new(gtk::Orientation::Vertical, 0);
    titles.set_hexpand(true);
    let name = gtk::Label::new(Some(&p.name));
    name.set_xalign(0.0);
    name.add_css_class("greybart-dev-title");
    let mut sub = if p.command.is_empty() { tr("shell").to_string() } else { p.command.clone() };
    if let Some(dir) = p.env.get("CLAUDE_CONFIG_DIR") {
        sub.push_str(&format!("  ·  {dir}"));
    }
    let subtitle = gtk::Label::new(Some(&sub));
    subtitle.set_xalign(0.0);
    subtitle.set_ellipsize(gtk::pango::EllipsizeMode::End);
    subtitle.add_css_class("greybart-dev-sub");
    titles.append(&name);
    titles.append(&subtitle);
    let edit = gtk::Button::from_icon_name("document-edit-symbolic");
    edit.add_css_class("flat");
    edit.set_tooltip_text(Some(tr("Edit")));
    let w = Rc::downgrade(win);
    let pn = p.name.clone();
    edit.connect_clicked(move |_| {
        if let Some(w) = w.upgrade() {
            edit_dialog(&w, find(&pn));
        }
    });
    head.append(&dot);
    head.append(&titles);
    head.append(&edit);

    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    buttons.set_homogeneous(true);
    for (label, icon, place) in [
        (tr("Tab"), "tab-new-symbolic", Place::Tab),
        (tr("Right"), "view-dual-symbolic", Place::Split(Dir::Right)),
        (tr("Down"), "view-paged-symbolic", Place::Split(Dir::Down)),
    ] {
        let b = gtk::Button::new();
        let content = adw::ButtonContent::builder().icon_name(icon).label(label).build();
        b.set_child(Some(&content));
        b.add_css_class("greybart-dev-chip");
        let w = Rc::downgrade(win);
        let pn = p.name.clone();
        b.connect_clicked(move |_| {
            if let Some(w) = w.upgrade() {
                open(&w, &pn, place);
            }
        });
        buttons.append(&b);
    }
    card.append(&head);
    card.append(&buttons);
    card.upcast()
}

/// Add / edit / duplicate / delete a profile.
pub fn edit_dialog(win: &Rc<Window>, existing: Option<Profile>) {
    let p = existing.clone().unwrap_or_else(|| Profile {
        name: tr("New profile").to_string(),
        ..Default::default()
    });
    let original = existing.as_ref().map(|e| e.name.clone());

    let name = adw::EntryRow::builder().title(tr("Name")).text(&p.name).build();
    let command = adw::EntryRow::builder().title(tr("Command (empty = shell)")).text(&p.command).build();
    let cwd = adw::EntryRow::builder()
        .title(tr("Folder (empty = current folder)"))
        .text(p.cwd.clone().unwrap_or_default())
        .build();
    let env_text: String = p.env.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join(" ");
    let env = adw::EntryRow::builder().title(tr("Environment (KEY=value …)")).text(&env_text).build();
    let unset = adw::EntryRow::builder()
        .title(tr("Remove variables (space separated)"))
        .text(p.env_unset.join(" "))
        .build();
    let icon = adw::EntryRow::builder().title(tr("Icon (Nerd Font glyph)")).text(&p.icon).build();
    let color_btn = gtk::ColorDialogButton::new(Some(gtk::ColorDialog::new()));
    color_btn.set_rgba(&parse_color(&p.color));
    color_btn.set_valign(gtk::Align::Center);
    let color = adw::ActionRow::builder().title(tr("Color")).build();
    color.add_suffix(&color_btn);

    let group = adw::PreferencesGroup::new();
    for r in [&name, &command, &cwd, &env, &unset, &icon] {
        group.add(r);
    }
    group.add(&color);

    let save = gtk::Button::with_label(tr("Save"));
    save.add_css_class("suggested-action");
    let dup = gtk::Button::with_label(tr("Duplicate"));
    let del = gtk::Button::with_label(tr("Delete"));
    del.add_css_class("destructive-action");
    dup.set_sensitive(existing.is_some());
    del.set_sensitive(existing.is_some());
    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    buttons.set_homogeneous(true);
    buttons.append(&del);
    buttons.append(&dup);
    buttons.append(&save);

    let content = gtk::Box::new(gtk::Orientation::Vertical, 14);
    for m in [18] {
        content.set_margin_top(m);
        content.set_margin_bottom(m);
        content.set_margin_start(m);
        content.set_margin_end(m);
    }
    content.append(&group);
    content.append(&buttons);
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_content(Some(&content));
    let dialog = adw::Dialog::builder()
        .title(if existing.is_some() { tr("Edit profile") } else { tr("New profile") })
        .content_width(480)
        .child(&toolbar)
        .build();

    let collect = {
        let (name, command, cwd, env, unset, icon, color_btn) =
            (name.clone(), command.clone(), cwd.clone(), env.clone(), unset.clone(), icon.clone(), color_btn.clone());
        move || -> Profile {
            let rgba = color_btn.rgba();
            Profile {
                name: name.text().trim().to_string(),
                command: command.text().trim().to_string(),
                cwd: Some(cwd.text().trim().to_string()).filter(|s| !s.is_empty()),
                env: env
                    .text()
                    .split_whitespace()
                    .filter_map(|kv| kv.split_once('='))
                    .map(|(k, v)| (k.to_string(), v.to_string()))
                    .collect(),
                env_unset: unset.text().split_whitespace().map(String::from).collect(),
                color: format!(
                    "#{:02x}{:02x}{:02x}",
                    (rgba.red() * 255.0) as u8,
                    (rgba.green() * 255.0) as u8,
                    (rgba.blue() * 255.0) as u8
                ),
                icon: Some(icon.text().trim().to_string()).filter(|s| !s.is_empty()).unwrap_or("\u{f489}".into()),
            }
        }
    };

    let d = dialog.downgrade();
    let c = collect.clone();
    let orig = original.clone();
    let w = Rc::downgrade(win);
    save.connect_clicked(move |_| {
        let np = c();
        if np.name.is_empty() {
            return;
        }
        store::update(|cfg| {
            if let Some(o) = &orig
                && let Some(slot) = cfg.profiles.iter_mut().find(|x| &x.name == o)
            {
                *slot = np.clone();
            } else if let Some(slot) = cfg.profiles.iter_mut().find(|x| x.name == np.name) {
                *slot = np.clone();
            } else {
                cfg.profiles.push(np.clone());
            }
        });
        super::notify_changed();
        if let Some(w) = w.upgrade() {
            w.refresh_titles();
        }
        if let Some(d) = d.upgrade() {
            d.close();
        }
    });
    let d = dialog.downgrade();
    let c = collect;
    dup.connect_clicked(move |_| {
        let mut np = c();
        let base = np.name.clone();
        let names: Vec<String> = store::get().profiles.into_iter().map(|p| p.name).collect();
        let mut n = 2;
        np.name = format!("{base} {n}");
        while names.contains(&np.name) {
            n += 1;
            np.name = format!("{base} {n}");
        }
        store::update(|cfg| cfg.profiles.push(np));
        super::notify_changed();
        if let Some(d) = d.upgrade() {
            d.close();
        }
    });
    let d = dialog.downgrade();
    del.connect_clicked(move |_| {
        if let Some(o) = &original {
            store::update(|cfg| cfg.profiles.retain(|x| &x.name != o));
            super::notify_changed();
        }
        if let Some(d) = d.upgrade() {
            d.close();
        }
    });
    dialog.present(Some(&win.win));
    let _ = glib::idle_add_local_once(move || {
        name.grab_focus();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_claude_accounts() {
        let home = std::env::temp_dir().join(format!("greybart-test-home-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(home.join(".claude")).unwrap();
        std::fs::create_dir_all(home.join(".claude-work/projects")).unwrap();
        // Not an account dir (no marker files).
        std::fs::create_dir_all(home.join(".claude-junk")).unwrap();
        let profiles = detect_in(&home, &|n| n == "claude" || n == "codex");
        let names: Vec<&str> = profiles.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["Shell", "Claude · Personal", "Claude · Work", "Codex"]);
        assert_eq!(profiles[1].env_unset, ["CLAUDE_CONFIG_DIR"]);
        assert!(profiles[2].env["CLAUDE_CONFIG_DIR"].ends_with(".claude-work"));
        assert_ne!(profiles[1].color, profiles[2].color);
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn short_names() {
        assert_eq!(short_name("Claude · Work"), "Work");
        assert_eq!(short_name("Codex"), "Codex");
    }
}
