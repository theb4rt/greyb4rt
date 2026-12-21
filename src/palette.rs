//! Command palette (ctrl+shift+space): fuzzy-search every action, theme and
//! setting, then run it with Enter.

use std::rc::Rc;

use adw::prelude::*;
use gtk::glib;

use crate::i18n::{Lang, lang, tr, trf};
use crate::keybinds::{Action, Dir};
use crate::state::state;
use crate::theme;
use crate::window::Window;

/// Human label for an action (used by the palette and the shortcuts list).
pub fn label(a: &Action) -> String {
    let s = match a {
        Action::Copy => tr("Copy"),
        Action::Paste => tr("Paste"),
        Action::SelectAll => tr("Select all"),
        Action::IncreaseFont(_) => tr("Increase font size"),
        Action::DecreaseFont(_) => tr("Decrease font size"),
        Action::ResetFont => tr("Reset font size"),
        Action::ScrollPageUp => "Page up",
        Action::ScrollPageDown => "Page down",
        Action::ScrollTop => tr("Scroll to top"),
        Action::ScrollBottom => tr("Scroll to bottom"),
        Action::JumpToPrompt(d) if *d < 0 => tr("Previous prompt"),
        Action::JumpToPrompt(_) => tr("Next prompt"),
        Action::Search => tr("Search"),
        Action::ToggleFullscreen => tr("Fullscreen"),
        Action::ToggleMaximize => tr("Toggle maximize"),
        Action::ToggleDecorations => tr("Toggle title bar"),
        Action::ToggleQuickTerminal => tr("Quick terminal"),
        Action::NewWindow => tr("New window"),
        Action::NewTab => tr("New tab"),
        Action::CloseTab => tr("Close tab"),
        Action::NextTab => "Next tab",
        Action::PreviousTab => "Previous tab",
        Action::GotoTab(n) => return format!("Tab {n}"),
        Action::MoveTab(d) => return format!("Move tab {d:+}"),
        Action::NewSplit(Dir::Right) | Action::NewSplit(Dir::Left) => tr("Split right"),
        Action::NewSplit(_) => tr("Split down"),
        Action::CloseSurface => tr("Close pane"),
        Action::ToggleSplitZoom => tr("Zoom pane"),
        Action::EqualizeSplits => tr("Equalize panes"),
        Action::GotoSplit(d) => return format!("Focus pane {d:?}"),
        Action::ResizeSplit(d, _) => return format!("Resize pane {d:?}"),
        Action::ReloadConfig => tr("Reload config"),
        Action::OpenConfig => tr("Open config file"),
        Action::ToggleTransparency => tr("Toggle transparency"),
        Action::OpacityUp => tr("Increase opacity"),
        Action::OpacityDown => tr("Decrease opacity"),
        Action::ThemePicker => tr("Theme picker"),
        Action::NextTheme => tr("Next theme"),
        Action::PreviousTheme => tr("Previous theme"),
        Action::CommandPalette => tr("Command palette"),
        Action::ControlCenter => tr("Control center"),
        Action::OpenSettings => tr("Settings"),
        Action::About => tr("About GR3YB4RT"),
        Action::ToggleDevPanel => tr("DEV panel"),
        Action::OpenProfile => tr("Open profile…"),
        Action::OpenProject => tr("Open project…"),
        Action::AiCommand => tr("AI: text → command"),
        Action::AiExplain => tr("AI: explain last command"),
        Action::UndoCloseTab => tr("Reopen closed tab"),
        Action::CopyMode => tr("Copy mode (vim keys)"),
        Action::Hints => tr("Hints: copy URLs, paths, hashes…"),
    };
    s.to_string()
}

/// Subsequence fuzzy match; returns a score (higher is better).
pub fn fuzzy_score(query: &str, text: &str) -> Option<i32> {
    if query.is_empty() {
        return Some(0);
    }
    let text_l = text.to_lowercase();
    let q = query.to_lowercase();
    if let Some(pos) = text_l.find(&q) {
        // Contiguous matches win, earlier is better.
        return Some(1000 - pos as i32);
    }
    let mut score = 0;
    let mut last = None;
    let mut chars = text_l.char_indices();
    for qc in q.chars() {
        let (i, _) = chars.by_ref().find(|(_, c)| *c == qc)?;
        score += match last {
            Some(l) if i == l + 1 => 10,
            _ => 1,
        };
        last = Some(i);
    }
    Some(score)
}

pub struct Entry {
    pub title: String,
    pub subtitle: String,
    pub accel: Option<String>,
    pub run: Rc<dyn Fn(&Rc<Window>)>,
}

impl Entry {
    pub fn new(title: String, subtitle: String, run: impl Fn(&Rc<Window>) + 'static) -> Self {
        Self { title, subtitle, accel: None, run: Rc::new(run) }
    }
}

fn entries() -> Vec<Entry> {
    let binds = state().keybinds.borrow().clone();
    let accel_for = |a: &Action| {
        binds
            .iter()
            .find(|(_, b)| b == a)
            .map(|(t, _)| gtk::accelerator_name(t.key, t.mods).to_string())
    };
    let actions = [
        Action::NewTab,
        Action::NewWindow,
        Action::NewSplit(Dir::Right),
        Action::NewSplit(Dir::Down),
        Action::CloseSurface,
        Action::CloseTab,
        Action::ToggleSplitZoom,
        Action::EqualizeSplits,
        Action::Search,
        Action::Copy,
        Action::Paste,
        Action::SelectAll,
        Action::ToggleTransparency,
        Action::OpacityUp,
        Action::OpacityDown,
        Action::IncreaseFont(1.0),
        Action::DecreaseFont(1.0),
        Action::ResetFont,
        Action::NextTheme,
        Action::PreviousTheme,
        Action::ThemePicker,
        Action::JumpToPrompt(-1),
        Action::JumpToPrompt(1),
        Action::ScrollTop,
        Action::ScrollBottom,
        Action::ToggleFullscreen,
        Action::ToggleMaximize,
        Action::ToggleDecorations,
        Action::ToggleQuickTerminal,
        Action::ControlCenter,
        Action::UndoCloseTab,
        Action::CopyMode,
        Action::Hints,
        Action::ToggleDevPanel,
        Action::OpenProfile,
        Action::OpenProject,
        Action::AiCommand,
        Action::AiExplain,
        Action::OpenSettings,
        Action::OpenConfig,
        Action::ReloadConfig,
        Action::About,
    ];
    let mut out: Vec<Entry> = actions
        .into_iter()
        .map(|a| Entry {
            title: label(&a),
            subtitle: String::new(),
            accel: accel_for(&a),
            run: Rc::new(move |w: &Rc<Window>| w.dispatch(&a)),
        })
        .collect();
    for t in theme::all_themes() {
        out.push(Entry {
            title: trf("Theme: {}", &[&t.name]),
            subtitle: t.background.to_hex(),
            accel: None,
            run: Rc::new(move |_| crate::settings::set_theme(&t)),
        });
    }
    let (title, target) = match lang() {
        Lang::En => (tr("Switch language to Spanish"), Lang::Es),
        Lang::Es => (tr("Switch language to English"), Lang::En),
    };
    out.push(Entry {
        title: title.to_string(),
        subtitle: String::new(),
        accel: None,
        run: Rc::new(move |_| crate::settings::set_language(target)),
    });
    for p in crate::dev::store::get().profiles {
        let name = p.name.clone();
        out.push(Entry::new(
            trf("Profile: {}", &[&p.name]),
            p.command.clone(),
            move |w| crate::dev::profiles::open(w, &name, crate::dev::profiles::Place::Tab),
        ));
    }
    out
}

/// Pick a profile: Enter opens a tab; entries for splits too.
pub fn show_profiles(win: &Rc<Window>) {
    use crate::dev::profiles::{Place, open};
    let mut v = Vec::new();
    for p in crate::dev::store::get().profiles {
        for (suffix, place) in [
            ("", Place::Tab),
            (tr(" · split right"), Place::Split(Dir::Right)),
            (tr(" · split down"), Place::Split(Dir::Down)),
        ] {
            let name = p.name.clone();
            v.push(Entry::new(format!("{} {}{suffix}", p.icon, p.name), p.command.clone(), move |w| {
                open(w, &name, place)
            }));
        }
    }
    show_entries(win, v, tr("Open profile…"));
}

pub fn show_projects(win: &Rc<Window>) {
    let w = Rc::downgrade(win);
    crate::dev::run_blocking(crate::dev::projects::projects, move |found| {
        let Some(win) = w.upgrade() else { return };
        let v = found
            .into_iter()
            .map(|p| {
                let ws = crate::dev::projects::workspace_for(&p.path).is_some();
                let sub = format!(
                    "{}{}{}",
                    p.branch.as_deref().map(|b| format!("\u{e725} {b} · ")).unwrap_or_default(),
                    crate::dev::store::contract(&p.path),
                    if ws { tr(" · workspace") } else { "" }
                );
                let path = p.path.clone();
                Entry::new(p.name.clone(), sub, move |w| crate::dev::projects::open_project(w, &path))
            })
            .collect();
        show_entries(&win, v, tr("Open project…"));
    });
}

pub fn show(win: &Rc<Window>) {
    show_entries(win, entries(), tr("Type a command…"));
}

pub fn show_entries(win: &Rc<Window>, entries: Vec<Entry>, placeholder: &str) {
    let entries = Rc::new(entries);

    let search = gtk::SearchEntry::new();
    search.set_placeholder_text(Some(placeholder));
    search.add_css_class("greybart-palette-entry");
    search.set_hexpand(true);

    let list = gtk::ListBox::new();
    list.add_css_class("greybart-palette-list");
    list.set_selection_mode(gtk::SelectionMode::Browse);
    list.set_activate_on_single_click(true);

    let empty = adw::StatusPage::builder()
        .icon_name("system-search-symbolic")
        .title(tr("No matching commands"))
        .build();
    empty.add_css_class("compact");
    list.set_placeholder(Some(&empty));

    let scroller = gtk::ScrolledWindow::new();
    scroller.set_child(Some(&list));
    list.set_adjustment(Some(&scroller.vadjustment()));
    scroller.set_min_content_height(360);
    scroller.set_max_content_height(460);
    scroller.set_propagate_natural_height(true);
    scroller.set_hscrollbar_policy(gtk::PolicyType::Never);

    let content = gtk::Box::new(gtk::Orientation::Vertical, 10);
    content.set_margin_top(14);
    content.set_margin_bottom(14);
    content.set_margin_start(14);
    content.set_margin_end(14);
    content.append(&search);
    content.append(&scroller);

    let dialog = adw::Dialog::builder().content_width(560).child(&content).build();
    dialog.add_css_class("greybart-palette");

    // Rows currently shown, mapped to entry indices.
    let shown: Rc<std::cell::RefCell<Vec<usize>>> = Rc::default();
    let refill = {
        let list = list.clone();
        let entries = entries.clone();
        let shown = shown.clone();
        move |q: &str| {
            while let Some(c) = list.first_child() {
                list.remove(&c);
            }
            let mut scored: Vec<(i32, usize)> = entries
                .iter()
                .enumerate()
                .filter_map(|(i, e)| {
                    fuzzy_score(q, &e.title)
                        .or_else(|| fuzzy_score(q, &e.subtitle).map(|s| s / 2))
                        .map(|s| (s, i))
                })
                .collect();
            scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
            let mut sh = shown.borrow_mut();
            sh.clear();
            for (_, i) in scored {
                let e = &entries[i];
                let row = adw::ActionRow::builder()
                    .title(glib::markup_escape_text(&e.title))
                    .activatable(true)
                    .build();
                if !e.subtitle.is_empty() {
                    row.set_subtitle(&e.subtitle);
                }
                if let Some(a) = &e.accel {
                    let sl = adw::ShortcutLabel::new(a);
                    sl.set_valign(gtk::Align::Center);
                    row.add_suffix(&sl);
                }
                list.append(&row);
                sh.push(i);
            }
            if let Some(first) = list.row_at_index(0) {
                list.select_row(Some(&first));
            }
        }
    };
    refill("");

    let run_index = {
        let entries = entries.clone();
        let shown = shown.clone();
        let dialog = dialog.downgrade();
        let win = Rc::downgrade(win);
        move |idx: i32| {
            let Some(&i) = shown.borrow().get(idx.max(0) as usize) else { return };
            let run = entries[i].run.clone();
            if let Some(d) = dialog.upgrade() {
                d.close();
            }
            if let Some(w) = win.upgrade() {
                glib::idle_add_local_once(move || run(&w));
            }
        }
    };

    let r = refill.clone();
    search.connect_search_changed(move |e| r(&e.text()));
    // The search entry swallows Escape (it emits stop-search), so the dialog
    // never sees it: close the palette from here.
    let d = dialog.downgrade();
    search.connect_stop_search(move |_| {
        if let Some(d) = d.upgrade() {
            d.close();
        }
    });
    let ri = run_index.clone();
    let l = list.clone();
    search.connect_activate(move |_| {
        let idx = l.selected_row().map(|r| r.index()).unwrap_or(0);
        ri(idx);
    });
    // Arrow keys move the selection while typing.
    let l = list.clone();
    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    let d = dialog.downgrade();
    keys.connect_key_pressed(move |_, key, _, _| {
        if key == gtk::gdk::Key::Escape {
            if let Some(d) = d.upgrade() {
                d.close();
            }
            return glib::Propagation::Stop;
        }
        let cur = l.selected_row().map(|r| r.index()).unwrap_or(-1);
        let next = match key {
            gtk::gdk::Key::Down => cur + 1,
            gtk::gdk::Key::Up => cur - 1,
            _ => return glib::Propagation::Proceed,
        };
        if let Some(row) = l.row_at_index(next.max(0)) {
            // Keep focus in the search entry; just move the highlight.
            l.select_row(Some(&row));
            if let Some(adj) = l.adjustment() {
                let y = row
                    .compute_point(&l, &gtk::graphene::Point::new(0.0, 0.0))
                    .map(|p| p.y() as f64)
                    .unwrap_or(0.0);
                let h = row.height() as f64;
                if y < adj.value() {
                    adj.set_value(y);
                } else if y + h > adj.value() + adj.page_size() {
                    adj.set_value(y + h - adj.page_size());
                }
            }
        }
        glib::Propagation::Stop
    });
    search.add_controller(keys);
    let ri = run_index;
    list.connect_row_activated(move |_, row| ri(row.index()));

    dialog.present(Some(&win.win));
    search.grab_focus();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fuzzy() {
        assert!(fuzzy_score("spr", "Split right").is_some());
        assert!(fuzzy_score("xyz", "Split right").is_none());
        assert!(fuzzy_score("split", "Split right") > fuzzy_score("sprt", "Split right"));
        assert_eq!(fuzzy_score("", "anything"), Some(0));
    }
}
