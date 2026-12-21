//! Settings: persisting single options to config.toml and the Preferences dialog.

use adw::prelude::*;
use gtk::{glib, pango};

use crate::config::{Config, CursorStyle};
use crate::i18n::{Lang, tr};
use crate::keybinds::Action;
use crate::state::state;
use crate::theme::{self, Theme};
use crate::window;

/// Write `key = value` to config.toml and update the in-memory config.
/// `live` re-applies the whole config (fonts, cursor, keybinds...) to every terminal.
fn save(key: &str, value: toml::Value, live: bool, f: impl FnOnce(&mut Config)) {
    if let Err(e) = Config::persist_value(key, &value.to_string()) {
        log::warn!("could not save {key}: {e:#}");
    }
    let st = state();
    if live {
        let mut cfg = st.config.borrow().clone();
        f(&mut cfg);
        let opacity = st.opacity.get();
        window::apply_config_all(cfg, None);
        // Keep a live-toggled opacity unless this change was the opacity itself.
        if key != "background_opacity" {
            st.set_opacity(opacity);
        }
    } else {
        f(&mut st.config.borrow_mut());
    }
}

pub fn set_theme(t: &Theme) {
    state().set_theme(t.clone());
    save("theme", t.name.clone().into(), false, |c| c.theme = t.name.clone());
}

pub fn set_language(l: Lang) {
    save("language", l.code().into(), false, |c| c.language = l.code().into());
    window::refresh_all_chrome();
    for w in window::all_windows() {
        w.toast(tr("Language: English"));
    }
}

pub fn persist_opacity(v: f64) {
    let v = (v * 100.0).round() / 100.0;
    save("background_opacity", v.into(), false, |c| c.background_opacity = v);
}

// ── Row helpers ─────────────────────────────────────────────────────────

fn switch_row(
    title: &str,
    subtitle: Option<&str>,
    value: bool,
    key: &'static str,
    live: bool,
    set: fn(&mut Config, bool),
) -> adw::SwitchRow {
    let row = adw::SwitchRow::builder().title(title).active(value).build();
    if let Some(s) = subtitle {
        row.set_subtitle(s);
    }
    row.connect_active_notify(move |r| {
        let v = r.is_active();
        save(key, v.into(), live, |c| set(c, v));
    });
    row
}

#[allow(clippy::too_many_arguments)]
fn spin_row(
    title: &str,
    subtitle: Option<&str>,
    value: f64,
    (min, max, step): (f64, f64, f64),
    key: &'static str,
    live: bool,
    to_toml: fn(f64) -> toml::Value,
    set: fn(&mut Config, f64),
) -> adw::SpinRow {
    let row = adw::SpinRow::with_range(min, max, step);
    row.set_title(title);
    if let Some(s) = subtitle {
        row.set_subtitle(s);
    }
    row.set_value(value);
    // Debounce: save once the value settles.
    let pending: std::rc::Rc<std::cell::RefCell<Option<glib::SourceId>>> = Default::default();
    row.connect_value_notify(move |r| {
        let v = r.value();
        if let Some(id) = pending.borrow_mut().take() {
            id.remove();
        }
        let pend = pending.clone();
        *pending.borrow_mut() = Some(glib::timeout_add_local_once(
            std::time::Duration::from_millis(350),
            move || {
                pend.borrow_mut().take();
                save(key, to_toml(v), live, |c| set(c, v));
            },
        ));
    });
    row
}

fn combo_row(title: &str, subtitle: Option<&str>, items: &[&str], selected: u32) -> adw::ComboRow {
    let model = gtk::StringList::new(items);
    let row = adw::ComboRow::builder().title(title).model(&model).selected(selected).build();
    if let Some(s) = subtitle {
        row.set_subtitle(s);
    }
    row
}

fn group(title: &str) -> adw::PreferencesGroup {
    adw::PreferencesGroup::builder().title(glib::markup_escape_text(title)).build()
}

fn int(v: f64) -> toml::Value {
    (v.round() as i64).into()
}
fn float(v: f64) -> toml::Value {
    ((v * 100.0).round() / 100.0).into()
}
fn pct(v: f64) -> toml::Value {
    ((v / 100.0 * 100.0).round() / 100.0).into()
}

// ── Pages ───────────────────────────────────────────────────────────────

fn general_page(cfg: &Config) -> adw::PreferencesPage {
    let page = adw::PreferencesPage::builder()
        .title(tr("General"))
        .icon_name("preferences-system-symbolic")
        .build();

    let g = group(tr("Language"));
    let langs = [tr("English"), tr("Spanish")];
    let sel = if Lang::parse(&cfg.language) == Lang::Es { 1 } else { 0 };
    let row = combo_row(tr("Language"), None, &langs, sel);
    row.connect_selected_notify(|r| {
        let l = if r.selected() == 1 { Lang::Es } else { Lang::En };
        if l != crate::i18n::lang() {
            set_language(l);
        }
    });
    g.add(&row);
    page.add(&g);

    let g = group(tr("Shell"));
    let shell = adw::EntryRow::builder()
        .title(tr("Command to run (empty = $SHELL)"))
        .text(cfg.shell.clone().unwrap_or_default())
        .show_apply_button(true)
        .build();
    shell.connect_apply(|r| {
        let text = r.text().trim().to_string();
        let value = if text.is_empty() { String::new() } else { text.clone() };
        save("shell", value.into(), false, |c| {
            c.shell = (!text.is_empty()).then_some(text.clone())
        });
    });
    g.add(&shell);
    g.add(&switch_row(
        tr("Shell integration"),
        Some(tr("Prompt marks and working directory (zsh). Your dotfiles are never modified")),
        cfg.shell_integration,
        "shell_integration",
        false,
        |c, v| c.shell_integration = v,
    ));
    g.add(&switch_row(
        tr("Inherit working directory"),
        Some(tr("New tabs and splits open in the current folder")),
        cfg.inherit_working_directory,
        "inherit_working_directory",
        false,
        |c, v| c.inherit_working_directory = v,
    ));
    g.add(&switch_row(
        tr("Restore session"),
        Some(tr("Reopen last windows, tabs, splits and folders (commands are not re-run)")),
        cfg.restore_session,
        "restore_session",
        false,
        |c, v| c.restore_session = v,
    ));
    page.add(&g);

    let g = group(tr("Notifications"));
    g.add(&switch_row(
        tr("Notify when long commands finish"),
        Some(tr("Only when the window is not focused")),
        cfg.notify_on_command_finish,
        "notify_on_command_finish",
        false,
        |c, v| c.notify_on_command_finish = v,
    ));
    g.add(&spin_row(
        tr("Minimum duration (seconds)"),
        None,
        cfg.notify_after_secs as f64,
        (1.0, 3600.0, 1.0),
        "notify_after_secs",
        false,
        int,
        |c, v| c.notify_after_secs = v as u64,
    ));
    page.add(&g);
    page
}

fn appearance_page(cfg: &Config) -> adw::PreferencesPage {
    let page = adw::PreferencesPage::builder()
        .title(tr("Appearance"))
        .icon_name("applications-graphics-symbolic")
        .build();

    // Theme
    let g = group(tr("Theme"));
    let themes = theme::all_themes();
    let names: Vec<&str> = themes.iter().map(|t| t.name.as_str()).collect();
    let current = state().theme.borrow().name.clone();
    let sel = themes.iter().position(|t| t.name == current).unwrap_or(0) as u32;
    let row = combo_row(tr("Theme"), None, &names, sel);
    let preview = crate::control_center::theme_preview(&themes[sel as usize], 72, 40);
    preview.set_valign(gtk::Align::Center);
    row.add_prefix(&preview);
    let themes_c = themes.clone();
    row.connect_selected_notify(move |r| {
        if let Some(t) = themes_c.get(r.selected() as usize) {
            set_theme(t);
        }
    });
    g.add(&row);
    page.add(&g);

    // Logo
    let g = group(tr("Logo"));
    let mut ids: Vec<&'static str> = vec![crate::logo::FOLLOW_THEME];
    let mut labels: Vec<String> = vec![tr("Follow theme").to_string()];
    for p in crate::logo::PALETTES {
        ids.push(p.id);
        labels.push(p.name.to_string());
    }
    let label_refs: Vec<&str> = labels.iter().map(String::as_str).collect();
    let sel = ids.iter().position(|i| *i == cfg.logo_palette).unwrap_or(1) as u32;
    let lrow = combo_row(tr("Logo colors"), Some(tr("The grey hat in the header bar")), &label_refs, sel);
    let preview = gtk::Image::new();
    preview.set_pixel_size(36);
    preview.set_valign(gtk::Align::Center);
    let set_preview = |img: &gtk::Image| {
        if let Some(t) = crate::logo::texture(&crate::logo::svg(crate::logo::current(), true), 108) {
            img.set_paintable(Some(&t));
        }
    };
    set_preview(&preview);
    lrow.add_prefix(&preview);
    lrow.connect_selected_notify(move |r| {
        if let Some(id) = ids.get(r.selected() as usize) {
            let id = id.to_string();
            save("logo_palette", id.clone().into(), false, |c| c.logo_palette = id.clone());
            crate::window::refresh_logos();
            set_preview(&preview);
        }
    });
    g.add(&lrow);
    let sys = adw::SwitchRow::builder()
        .title(tr("Use as system icon"))
        .subtitle(tr("Dock and app grid. GNOME may need a log out / in to show it"))
        .active(cfg.logo_system_icon)
        .build();
    sys.connect_active_notify(|r| {
        let v = r.is_active();
        save("logo_system_icon", v.into(), false, |c| c.logo_system_icon = v);
        crate::logo::sync_system_icon();
    });
    g.add(&sys);
    page.add(&g);

    // Font
    let g = group(tr("Font"));
    let dialog = gtk::FontDialog::new();
    let mono = gtk::CustomFilter::new(|obj| {
        obj.downcast_ref::<pango::FontFamily>().is_some_and(|f| f.is_monospace())
    });
    dialog.set_filter(Some(&mono));
    let fbtn = gtk::FontDialogButton::new(Some(dialog));
    fbtn.set_level(gtk::FontLevel::Family);
    fbtn.set_font_desc(&pango::FontDescription::from_string(&cfg.font_family));
    fbtn.set_valign(gtk::Align::Center);
    fbtn.connect_font_desc_notify(|b| {
        if let Some(fam) = b.font_desc().and_then(|d| d.family()) {
            let fam = fam.to_string();
            if fam != state().config.borrow().font_family {
                save("font_family", fam.clone().into(), true, |c| c.font_family = fam.clone());
            }
        }
    });
    let frow = adw::ActionRow::builder().title(tr("Font family")).build();
    frow.add_suffix(&fbtn);
    g.add(&frow);
    g.add(&spin_row(
        tr("Font size"),
        None,
        cfg.font_size,
        (6.0, 48.0, 1.0),
        "font_size",
        true,
        float,
        |c, v| c.font_size = v,
    ));
    g.add(&switch_row(
        tr("Bold is bright"),
        None,
        cfg.bold_is_bright,
        "bold_is_bright",
        true,
        |c, v| c.bold_is_bright = v,
    ));
    page.add(&g);

    // Window
    let g = group(tr("Window"));
    g.add(&spin_row(
        tr("Background opacity (%)"),
        None,
        cfg.background_opacity * 100.0,
        (10.0, 100.0, 1.0),
        "background_opacity",
        true,
        pct,
        |c, v| c.background_opacity = v / 100.0,
    ));
    g.add(&spin_row(
        tr("Unfocused split opacity (%)"),
        None,
        cfg.unfocused_split_opacity * 100.0,
        (10.0, 100.0, 5.0),
        "unfocused_split_opacity",
        true,
        pct,
        |c, v| c.unfocused_split_opacity = v / 100.0,
    ));
    g.add(&spin_row(
        tr("Horizontal padding"),
        None,
        cfg.padding_x as f64,
        (0.0, 64.0, 1.0),
        "padding_x",
        true,
        int,
        |c, v| c.padding_x = v as u32,
    ));
    g.add(&spin_row(
        tr("Vertical padding"),
        None,
        cfg.padding_y as f64,
        (0.0, 64.0, 1.0),
        "padding_y",
        true,
        int,
        |c, v| c.padding_y = v as u32,
    ));
    g.add(&switch_row(
        tr("Tabs at the bottom"),
        Some(tr("Applies to new windows")),
        cfg.tabs_at_bottom,
        "tabs_at_bottom",
        false,
        |c, v| c.tabs_at_bottom = v,
    ));
    let scroll = adw::SwitchRow::builder()
        .title(tr("Scrollbar"))
        .subtitle(tr("Thin overlay scrollbar, shown while scrolling"))
        .active(cfg.scrollbar != "never")
        .build();
    scroll.connect_active_notify(|r| {
        let v = if r.is_active() { "auto" } else { "never" };
        save("scrollbar", v.into(), true, |c| c.scrollbar = v.into());
    });
    g.add(&scroll);
    let lig = adw::SwitchRow::builder()
        .title(tr("Font ligatures"))
        .subtitle(tr("Draw -> => != as joined glyphs (JetBrains Mono, Fira Code…)"))
        .active(!cfg.font_features.contains("calt=0"))
        .build();
    lig.connect_active_notify(|r| {
        let v = if r.is_active() { "" } else { "calt=0,liga=0" };
        save("font_features", v.into(), true, |c| c.font_features = v.into());
    });
    g.add(&lig);
    page.add(&g);

    // Cursor
    let g = group(tr("Cursor"));
    let styles = [tr("Block"), tr("Bar"), tr("Underline")];
    let sel = match cfg.cursor_style {
        CursorStyle::Block => 0,
        CursorStyle::Bar => 1,
        CursorStyle::Underline => 2,
    };
    let row = combo_row(tr("Cursor style"), None, &styles, sel);
    row.connect_selected_notify(|r| {
        let (name, style) = match r.selected() {
            1 => ("bar", CursorStyle::Bar),
            2 => ("underline", CursorStyle::Underline),
            _ => ("block", CursorStyle::Block),
        };
        save("cursor_style", name.into(), true, |c| c.cursor_style = style);
    });
    g.add(&row);
    g.add(&switch_row(
        tr("Blinking cursor"),
        None,
        cfg.cursor_blink,
        "cursor_blink",
        true,
        |c, v| c.cursor_blink = v,
    ));
    page.add(&g);
    page
}

fn behavior_page(cfg: &Config) -> adw::PreferencesPage {
    let page = adw::PreferencesPage::builder()
        .title(tr("Behavior"))
        .icon_name("input-mouse-symbolic")
        .build();
    let g = group(tr("Mouse & clipboard"));
    g.add(&switch_row(
        tr("Copy on select"),
        None,
        cfg.copy_on_select,
        "copy_on_select",
        false,
        |c, v| c.copy_on_select = v,
    ));
    g.add(&switch_row(
        tr("Right click pastes"),
        None,
        cfg.right_click_paste,
        "right_click_paste",
        false,
        |c, v| c.right_click_paste = v,
    ));
    g.add(&switch_row(
        tr("Hide mouse while typing"),
        None,
        cfg.mouse_hide_while_typing,
        "mouse_hide_while_typing",
        false,
        |c, v| c.mouse_hide_while_typing = v,
    ));
    g.add(&spin_row(
        tr("Scroll speed"),
        None,
        cfg.mouse_scroll_multiplier,
        (1.0, 20.0, 1.0),
        "mouse_scroll_multiplier",
        false,
        float,
        |c, v| c.mouse_scroll_multiplier = v,
    ));
    g.add(&spin_row(
        tr("Scrollback lines"),
        Some(tr("Applies to new windows")),
        cfg.scrollback_lines as f64,
        (1000.0, 10_000_000.0, 1000.0),
        "scrollback_lines",
        false,
        int,
        |c, v| c.scrollback_lines = v as usize,
    ));
    page.add(&g);
    page
}

fn advanced_page(cfg: &Config, parent: &gtk::Widget) -> adw::PreferencesPage {
    let page = adw::PreferencesPage::builder()
        .title(tr("Advanced"))
        .icon_name("applications-engineering-symbolic")
        .build();

    let g = group(tr("GPU renderer"));
    let renderers = ["auto", "vulkan", "ngl", "gl", "cairo"];
    let labels = [tr("Automatic"), "Vulkan", "NGL", "GL", "Cairo (CPU)"];
    let sel = renderers.iter().position(|r| *r == cfg.renderer).unwrap_or(0) as u32;
    let row = combo_row(
        tr("GPU renderer"),
        Some(tr("Requires restart · try NGL if you see lag on NVIDIA")),
        &labels,
        sel,
    );
    row.connect_selected_notify(move |r| {
        let v = renderers[r.selected() as usize].to_string();
        save("renderer", v.clone().into(), false, |c| c.renderer = v.clone());
    });
    g.add(&row);
    page.add(&g);

    let g = group(tr("Quick terminal"));
    g.add(&spin_row(
        tr("Quick terminal height (%)"),
        None,
        cfg.quick_terminal_height * 100.0,
        (10.0, 100.0, 5.0),
        "quick_terminal_height",
        false,
        pct,
        |c, v| c.quick_terminal_height = v / 100.0,
    ));
    g.add(&switch_row(
        tr("Hide when focus is lost"),
        None,
        cfg.quick_terminal_autohide,
        "quick_terminal_autohide",
        false,
        |c, v| c.quick_terminal_autohide = v,
    ));
    let install = adw::ActionRow::builder()
        .title(tr("Install GNOME shortcut (Ctrl+`)"))
        .subtitle(tr("Runs `greyb4rt --quick` from anywhere"))
        .build();
    let btn = gtk::Button::with_label(tr("Install"));
    btn.set_valign(gtk::Align::Center);
    btn.add_css_class("suggested-action");
    btn.connect_clicked(|_| {
        let msg = match crate::quick::install_gnome_shortcut("<Control>grave") {
            Ok(()) => tr("Quick terminal shortcut installed: Ctrl+`").to_string(),
            Err(e) => crate::i18n::trf("Could not install shortcut: {}", &[&e]),
        };
        for w in window::all_windows() {
            w.toast(&msg);
        }
    });
    install.add_suffix(&btn);
    g.add(&install);
    page.add(&g);

    let g = group(tr("Config file"));
    let path = crate::config::config_path().map(|p| p.display().to_string()).unwrap_or_default();
    let row = adw::ActionRow::builder().title(tr("Config file")).subtitle(&path).build();
    let open = gtk::Button::with_label(tr("Open"));
    open.set_valign(gtk::Align::Center);
    let parent = parent.downgrade();
    open.connect_clicked(move |_| {
        if let Some(w) = parent.upgrade().and_then(|p| window::window_for(&p)) {
            w.dispatch(&Action::OpenConfig);
        }
    });
    row.add_suffix(&open);
    g.add(&row);
    page.add(&g);
    page
}

fn shortcuts_page() -> adw::PreferencesPage {
    let page = adw::PreferencesPage::builder()
        .title(tr("Shortcuts"))
        .icon_name("preferences-desktop-keyboard-shortcuts-symbolic")
        .build();
    let g = group(tr("Shortcuts"));
    g.set_description(Some(tr("Edit them in the [keybinds] section of config.toml")));
    let binds = state().keybinds.borrow().clone();
    let mut rows: Vec<(String, String)> = binds
        .iter()
        .map(|(t, a)| (crate::palette::label(a), gtk::accelerator_name(t.key, t.mods).to_string()))
        .collect();
    rows.sort();
    for (label, accel) in rows {
        let row = adw::ActionRow::builder().title(glib::markup_escape_text(&label)).build();
        let sl = adw::ShortcutLabel::new(&accel);
        sl.set_valign(gtk::Align::Center);
        row.add_suffix(&sl);
        g.add(&row);
    }
    page.add(&g);
    page
}

pub fn show(parent: &impl IsA<gtk::Widget>) {
    let cfg = state().config.borrow().clone();
    let dialog = adw::PreferencesDialog::builder().title(tr("Settings")).build();
    dialog.set_search_enabled(true);
    dialog.add(&general_page(&cfg));
    dialog.add(&appearance_page(&cfg));
    dialog.add(&behavior_page(&cfg));
    dialog.add(&advanced_page(&cfg, parent.upcast_ref()));
    dialog.add(&shortcuts_page());
    dialog.present(Some(parent));
}
