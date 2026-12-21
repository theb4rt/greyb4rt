//! Session restore (windows → tabs → splits → folders) and "undo close tab".
//!
//! Layouts reuse the workspace format (`dev::store::Layout`). Restored panes
//! get their folder and profile identity back, but their commands are never
//! re-run: reopening GR3YB4RT must not relaunch agents or watchers by itself.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use adw::prelude::*;
use gtk::glib;
use serde::{Deserialize, Serialize};

use crate::dev::store::WorkspaceTab;
use crate::split;
use crate::state::state;
use crate::window::{self, Window};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SessionFile {
    #[serde(default, rename = "windows")]
    pub windows: Vec<SavedWindow>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SavedWindow {
    #[serde(default)]
    pub selected: usize,
    #[serde(default)]
    pub maximized: bool,
    #[serde(default)]
    pub width: i32,
    #[serde(default)]
    pub height: i32,
    #[serde(default, rename = "tabs")]
    pub tabs: Vec<WorkspaceTab>,
}

const MAX_CLOSED: usize = 10;

thread_local! {
    static CLOSED: RefCell<Vec<WorkspaceTab>> = const { RefCell::new(Vec::new()) };
}

fn path() -> Option<PathBuf> {
    dirs::state_dir().map(|d| d.join("greyb4rt").join("session.toml"))
}

/// Strip the profile prefix tab titles carry ("󰚩 Work · ~/x" → "~/x").
fn plain_title(t: &str) -> String {
    t.rsplit(" · ").next().unwrap_or(t).to_string()
}

pub fn capture_tab(root: &gtk::Box, title: &str) -> Option<WorkspaceTab> {
    let first = root.first_child()?;
    Some(WorkspaceTab {
        title: plain_title(title),
        layout: crate::dev::projects::capture(&first, Path::new("/")),
    })
}

pub fn capture_window(w: &Window) -> SavedWindow {
    let pages = w.pages();
    let selected = w.selected_page().and_then(|s| pages.iter().position(|p| p == &s)).unwrap_or(0);
    let tabs = pages
        .iter()
        .filter_map(|p| {
            let root = p.child().downcast::<gtk::Box>().ok()?;
            capture_tab(&root, &p.title())
        })
        .collect();
    SavedWindow { selected, maximized: w.win.is_maximized(), width: w.win.width(), height: w.win.height(), tabs }
}

fn write(file: &SessionFile) {
    let Some(p) = path() else { return };
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    match toml::to_string_pretty(file) {
        Ok(text) => {
            if std::fs::read_to_string(&p).ok().as_deref() != Some(text.as_str()) {
                let _ = std::fs::write(&p, text);
            }
        }
        Err(e) => log::warn!("session: {e}"),
    }
}

/// Save all normal windows (quick terminal excluded).
pub fn save(windows: &[Rc<Window>]) {
    let saved: Vec<SavedWindow> =
        windows.iter().filter(|w| !w.quick).map(|w| capture_window(w)).filter(|s| !s.tabs.is_empty()).collect();
    write(&SessionFile { windows: saved });
}

/// A normal window is closing: if it is the last one, it *is* the session.
pub fn on_window_closing(w: &Rc<Window>) {
    let others = window::all_windows().into_iter().filter(|o| !o.quick && !Rc::ptr_eq(o, w)).count();
    if !w.quick && others == 0 {
        save(&[w.clone()]);
    }
}

/// Periodic save, so a logout / crash still keeps the session.
pub fn start_autosave() {
    glib::timeout_add_local(Duration::from_secs(30), || {
        let wins = window::all_windows();
        if wins.iter().any(|w| !w.quick) {
            save(&wins);
        }
        glib::ControlFlow::Continue
    });
}

pub fn load() -> SessionFile {
    path()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|t| toml::from_str(&t).ok())
        .unwrap_or_default()
}

/// Rebuild one tab (no commands re-run).
pub fn open_tab(w: &Rc<Window>, tab: &WorkspaceTab) {
    let (widget, terms) = split::build_layout(&tab.layout, &|spec| {
        crate::dev::projects::pane_launch(spec, Path::new("/"), false)
    });
    w.add_tab(&widget, &terms, (!tab.title.is_empty()).then_some(tab.title.as_str()));
}

/// Restore the last session. Returns the windows created (empty = nothing to do).
pub fn restore(app: &adw::Application) -> Vec<Rc<Window>> {
    if !state().config.borrow().restore_session {
        return Vec::new();
    }
    let mut out = Vec::new();
    for sw in load().windows.into_iter().filter(|w| !w.tabs.is_empty()) {
        let w = Window::new_empty(app);
        if sw.width > 200 && sw.height > 150 {
            w.win.set_default_size(sw.width, sw.height);
        }
        for tab in &sw.tabs {
            open_tab(&w, tab);
        }
        w.select_tab(sw.selected);
        if sw.maximized {
            w.win.maximize();
        }
        out.push(w);
    }
    out
}

// ── Undo close tab ──────────────────────────────────────────────────────

pub fn remember_closed(tab: WorkspaceTab) {
    CLOSED.with(|c| {
        let mut c = c.borrow_mut();
        c.push(tab);
        if c.len() > MAX_CLOSED {
            c.remove(0);
        }
    });
}

pub fn reopen_closed(w: &Rc<Window>) -> bool {
    match CLOSED.with(|c| c.borrow_mut().pop()) {
        Some(tab) => {
            open_tab(w, &tab);
            true
        }
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dev::store::{Layout, PaneSpec};

    #[test]
    fn round_trip_and_titles() {
        let file = SessionFile {
            windows: vec![SavedWindow {
                selected: 1,
                maximized: true,
                width: 1200,
                height: 800,
                tabs: vec![
                    WorkspaceTab {
                        title: "a".into(),
                        layout: Layout::Pane(PaneSpec { cwd: Some("home/b4rt".into()), ..Default::default() }),
                    },
                    WorkspaceTab {
                        title: "b".into(),
                        layout: Layout::Split {
                            split: "down".into(),
                            ratio: 0.3,
                            a: Box::new(Layout::Pane(PaneSpec { profile: Some("Claude · Work".into()), ..Default::default() })),
                            b: Box::new(Layout::Pane(PaneSpec::default())),
                        },
                    },
                ],
            }],
        };
        let text = toml::to_string_pretty(&file).unwrap();
        assert_eq!(toml::from_str::<SessionFile>(&text).unwrap(), file);
        assert_eq!(plain_title("󰚩 Work · ~/Projects"), "~/Projects");
        assert_eq!(plain_title("~/x"), "~/x");
    }
}
