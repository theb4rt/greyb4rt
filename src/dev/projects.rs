//! Project picker (git repos under the project roots) and saved workspaces.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use adw::prelude::*;

use super::store::{self, Layout, PaneSpec, Workspace, WorkspaceTab};
use crate::i18n::{tr, trf};
use crate::split;
use crate::terminal::{LaunchOptions, TerminalWidget};
use crate::window::Window;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Project {
    pub name: String,
    pub path: PathBuf,
    pub branch: Option<String>,
}

/// Current branch from `.git/HEAD` (also handles worktrees / submodules,
/// where `.git` is a file pointing at the real git dir).
pub fn git_branch(dir: &Path) -> Option<String> {
    let mut cur = Some(dir);
    while let Some(d) = cur {
        let git = d.join(".git");
        let git_dir = if git.is_dir() {
            Some(git)
        } else if git.is_file() {
            let s = std::fs::read_to_string(&git).ok()?;
            let p = PathBuf::from(s.trim().strip_prefix("gitdir:")?.trim());
            Some(if p.is_absolute() { p } else { d.join(p) })
        } else {
            None
        };
        if let Some(g) = git_dir {
            let head = std::fs::read_to_string(g.join("HEAD")).ok()?;
            let head = head.trim();
            return Some(match head.strip_prefix("ref: refs/heads/") {
                Some(b) => b.to_string(),
                None => head.chars().take(8).collect(),
            });
        }
        cur = d.parent();
    }
    None
}

/// Root of the git repo containing `dir` (or `dir` itself).
pub fn repo_root(dir: &Path) -> PathBuf {
    let mut cur = Some(dir);
    while let Some(d) = cur {
        if d.join(".git").exists() {
            return d.to_path_buf();
        }
        cur = d.parent();
    }
    dir.to_path_buf()
}

/// Git repos under `roots`, at most `depth` levels down.
pub fn scan(roots: &[PathBuf], depth: usize) -> Vec<Project> {
    fn walk(dir: &Path, depth: usize, out: &mut Vec<Project>) {
        if dir.join(".git").exists() {
            out.push(Project {
                name: dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
                path: dir.to_path_buf(),
                branch: git_branch(dir),
            });
            return;
        }
        if depth == 0 {
            return;
        }
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        let mut dirs: Vec<PathBuf> = rd
            .filter_map(|e| e.ok())
            .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
            .map(|e| e.path())
            .filter(|p| {
                let n = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
                !n.starts_with('.') && !["node_modules", "target", "vendor", "venv", "dist", "build"].contains(&n)
            })
            .collect();
        dirs.sort();
        for d in dirs {
            walk(&d, depth - 1, out);
        }
    }
    let mut out = Vec::new();
    for r in roots {
        walk(r, depth, &mut out);
    }
    out
}

pub fn projects() -> Vec<Project> {
    let roots: Vec<PathBuf> = store::get().project_roots.iter().map(|r| store::expand(r)).collect();
    scan(&roots, 3)
}

pub fn workspace_for(dir: &Path) -> Option<Workspace> {
    store::get().workspaces.into_iter().find(|w| store::expand(&w.dir) == dir)
}

/// Open a project: its workspace layout if saved, else a tab in that folder.
pub fn open_project(win: &Rc<Window>, path: &Path) {
    match workspace_for(path) {
        Some(ws) => open_workspace(win, &ws),
        None => win.new_tab(LaunchOptions { working_directory: Some(path.to_path_buf()), ..Default::default() }),
    }
}

/// Launch options for a saved pane. `run` = also type its command (workspaces
/// yes; session restore / undo-close no).
pub fn pane_launch(spec: &PaneSpec, base: &Path, run: bool) -> LaunchOptions {
    let cwd = match &spec.cwd {
        Some(c) if c.starts_with('/') || c.starts_with('~') => store::expand(c),
        Some(c) => base.join(c),
        None => base.to_path_buf(),
    };
    let mut launch = match spec.profile.as_deref().and_then(super::profiles::find) {
        Some(p) => super::profiles::to_launch(&p, Some(cwd.clone())),
        None => LaunchOptions::default(),
    };
    if launch.working_directory.is_none() || spec.cwd.is_some() {
        launch.working_directory = Some(cwd);
    }
    if !run {
        launch.initial_input = None;
    } else if let Some(cmd) = spec.command.as_deref().filter(|c| !c.trim().is_empty()) {
        launch.initial_input = Some(cmd.to_string());
    }
    launch
}

pub fn open_workspace(win: &Rc<Window>, ws: &Workspace) {
    let base = store::expand(&ws.dir);
    for tab in &ws.tabs {
        let (widget, terms) = split::build_layout(&tab.layout, &|spec| pane_launch(spec, &base, true));
        win.add_tab(&widget, &terms, (!tab.title.is_empty()).then_some(tab.title.as_str()));
    }
    win.toast(&trf("Workspace “{}” opened", &[&ws.name]));
}

/// Snapshot the current tab's split tree as a workspace.
pub fn save_current_tab(win: &Rc<Window>) {
    let Some(t) = win.current_terminal() else { return };
    let Some(root) = split::root_of(&t) else { return };
    let Some(first) = root.first_child() else { return };
    let cwd = t.cwd().unwrap_or_else(|| dirs::home_dir().unwrap_or_default());
    let dir = repo_root(&cwd);
    let layout = capture(&first, &dir);
    let name = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "workspace".into());
    let title = win.page_title(&root).unwrap_or_default();
    // Tab titles carry the profile prefix ("󰚩 Work · "): keep only the rest.
    let title = title.rsplit(" · ").next().unwrap_or(&title).to_string();
    let mut name = name;
    store::update(|c| {
        let tab = WorkspaceTab { title: title.clone(), layout: layout.clone() };
        match c.workspaces.iter_mut().find(|w| store::expand(&w.dir) == dir) {
            // Saving again from the same project replaces the layout.
            Some(w) => {
                w.tabs = vec![tab];
                name = w.name.clone();
            }
            None => c.workspaces.push(Workspace { name: name.clone(), dir: store::contract(&dir), tabs: vec![tab] }),
        }
    });
    if let Some(e) = store::error() {
        win.toast(&trf("dev.toml has an error (not saved until fixed): {}", &[&e.lines().next().unwrap_or("")]));
        return;
    }
    super::notify_changed();
    win.toast(&trf("Saved workspace “{}”", &[&name]));
}

/// Snapshot of a split tree (`base` makes pane folders relative).
pub fn capture(w: &gtk::Widget, base: &Path) -> Layout {
    if let Some(p) = w.downcast_ref::<gtk::Paned>() {
        let horizontal = p.orientation() == gtk::Orientation::Horizontal;
        let size = if horizontal { p.width() } else { p.height() };
        let ratio = if size > 0 { (p.position() as f64 / size as f64 * 100.0).round() / 100.0 } else { 0.5 };
        let (Some(a), Some(b)) = (p.start_child(), p.end_child()) else {
            return Layout::Pane(PaneSpec::default());
        };
        return Layout::Split {
            split: if horizontal { "right" } else { "down" }.into(),
            ratio,
            a: Box::new(capture(&a, base)),
            b: Box::new(capture(&b, base)),
        };
    }
    let Some(t) = split::terminals_in(w).into_iter().next() else {
        return Layout::Pane(PaneSpec::default());
    };
    Layout::Pane(pane_spec(&t, base))
}

fn pane_spec(t: &TerminalWidget, base: &Path) -> PaneSpec {
    let cwd = t.cwd().map(|c| match c.strip_prefix(base) {
        Ok(rel) if rel.as_os_str().is_empty() => None,
        Ok(rel) => Some(rel.display().to_string()),
        Err(_) => Some(store::contract(&c)),
    });
    let profile = t.profile().filter(|p| p != "Shell");
    // A profile already knows its command; otherwise record what runs now.
    let command = if profile.is_some() {
        None
    } else {
        t.foreground_process().map(|fg| fg.argv.join(" ")).filter(|c| !c.is_empty())
    };
    PaneSpec { profile, command, cwd: cwd.flatten() }
}

// ── Panel page ──────────────────────────────────────────────────────────

pub fn page(win: &Rc<Window>) -> gtk::Widget {
    let root = gtk::Box::new(gtk::Orientation::Vertical, 8);
    let search = gtk::SearchEntry::new();
    search.set_placeholder_text(Some(tr("Filter projects…")));
    let list = gtk::Box::new(gtk::Orientation::Vertical, 6);
    let roots = gtk::Label::new(None);
    roots.set_xalign(0.0);
    roots.set_wrap(true);
    roots.add_css_class("greybart-dev-sub");
    let save = gtk::Button::with_label(tr("Save this tab as workspace"));
    save.add_css_class("greybart-dev-action");
    save.set_tooltip_text(Some(tr("Remembers the splits, folders, profiles and commands of the current tab")));

    root.append(&search);
    root.append(&roots);
    root.append(&super::scrolled(&list));
    root.append(&save);

    let all: Rc<std::cell::RefCell<Vec<Project>>> = Rc::default();
    let render = {
        let list = list.clone();
        let all = all.clone();
        let search = search.clone();
        let win = Rc::downgrade(win);
        Rc::new(move || {
            while let Some(c) = list.first_child() {
                list.remove(&c);
            }
            let Some(w) = win.upgrade() else { return };
            let q = search.text().to_string();
            let mut items: Vec<(i32, Project)> = all
                .borrow()
                .iter()
                .filter_map(|p| crate::palette::fuzzy_score(&q, &p.name).map(|s| (s, p.clone())))
                .collect();
            items.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.name.cmp(&b.1.name)));
            for (_, p) in items.into_iter().take(80) {
                list.append(&project_row(&w, &p));
            }
        })
    };
    let rescan = {
        let all = all.clone();
        let render = render.clone();
        let roots = roots.clone();
        Rc::new(move || {
            let r = store::get().project_roots;
            roots.set_text(&trf("Roots: {} (edit project_roots in dev.toml)", &[&r.join(", ")]));
            let all = all.clone();
            let render = render.clone();
            super::run_blocking(projects, move |found| {
                *all.borrow_mut() = found;
                render();
            });
        })
    };
    rescan();
    let r = render.clone();
    search.connect_search_changed(move |_| r());
    let rs = rescan.clone();
    super::on_changed(move || rs());
    let w = Rc::downgrade(win);
    save.connect_clicked(move |_| {
        if let Some(w) = w.upgrade() {
            save_current_tab(&w);
        }
    });
    root.upcast()
}

fn project_row(win: &Rc<Window>, p: &Project) -> gtk::Widget {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    row.add_css_class("greybart-dev-card");
    row.add_css_class("greybart-project");
    let open = gtk::Button::new();
    open.add_css_class("flat");
    open.set_hexpand(true);
    let titles = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let has_ws = workspace_for(&p.path).is_some();
    let title = gtk::Label::new(Some(&format!("{}{}", p.name, if has_ws { "  \u{f0db}" } else { "" })));
    title.set_xalign(0.0);
    title.add_css_class("greybart-dev-title");
    let sub = gtk::Label::new(Some(&format!(
        "{}{}",
        p.branch.as_deref().map(|b| format!("\u{e725} {b}  ·  ")).unwrap_or_default(),
        store::contract(p.path.parent().unwrap_or(&p.path))
    )));
    sub.set_xalign(0.0);
    sub.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
    sub.add_css_class("greybart-dev-sub");
    titles.append(&title);
    titles.append(&sub);
    open.set_child(Some(&titles));
    open.set_tooltip_text(Some(if has_ws { tr("Open workspace") } else { tr("Open in a new tab") }));
    let w = Rc::downgrade(win);
    let path = p.path.clone();
    open.connect_clicked(move |_| {
        if let Some(w) = w.upgrade() {
            open_project(&w, &path);
        }
    });

    // Launch a profile (e.g. Claude) directly in this project.
    let menu = gtk::MenuButton::new();
    menu.set_icon_name("system-run-symbolic");
    menu.add_css_class("flat");
    menu.set_valign(gtk::Align::Center);
    menu.set_tooltip_text(Some(tr("Open a profile here")));
    let pop = gtk::Popover::new();
    let col = gtk::Box::new(gtk::Orientation::Vertical, 2);
    for prof in store::get().profiles {
        let b = gtk::Button::with_label(&format!("{}  {}", prof.icon, prof.name));
        b.add_css_class("flat");
        let w = Rc::downgrade(win);
        let (path, pop2) = (p.path.clone(), pop.downgrade());
        b.connect_clicked(move |_| {
            if let Some(pp) = pop2.upgrade() {
                pp.popdown();
            }
            if let Some(w) = w.upgrade() {
                w.new_tab(super::profiles::to_launch(&prof, Some(path.clone())));
            }
        });
        col.append(&b);
    }
    pop.set_child(Some(&col));
    menu.set_popover(Some(&pop));

    row.append(&open);
    row.append(&menu);
    row.upcast()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scans_repos_and_branches() {
        let root = std::env::temp_dir().join(format!("greybart-projects-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let a = root.join("work/api");
        std::fs::create_dir_all(a.join(".git")).unwrap();
        std::fs::write(a.join(".git/HEAD"), "ref: refs/heads/feature/login\n").unwrap();
        std::fs::create_dir_all(a.join("nested/.git")).unwrap(); // not descended into
        let b = root.join("tool");
        std::fs::create_dir_all(b.join(".git")).unwrap();
        std::fs::write(b.join(".git/HEAD"), "0123456789abcdef\n").unwrap();
        std::fs::create_dir_all(root.join("node_modules/x/.git")).unwrap();
        let found = scan(&[root.clone()], 3);
        let names: Vec<_> = found.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["tool", "api"]);
        assert_eq!(found[1].branch.as_deref(), Some("feature/login"));
        assert_eq!(found[0].branch.as_deref(), Some("01234567"));
        assert_eq!(git_branch(&a.join("src")).as_deref(), Some("feature/login"));
        assert_eq!(repo_root(&a.join("src/deep")), a);
        let _ = std::fs::remove_dir_all(&root);
    }
}
