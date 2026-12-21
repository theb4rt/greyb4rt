//! AI agent monitor: notices Claude/Codex/… running in a pane and tracks
//! whether it is working or waiting for you.
//!
//! Signals used:
//! - foreground process of the PTY (`tcgetpgrp` → /proc) to know an agent runs;
//! - PTY output activity: a TUI agent animates while it works, and goes quiet
//!   when it hands the turn back to you;
//! - explicit bell / OSC 9 / OSC 777 notifications.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

use adw::prelude::*;
use gtk::{gio, glib};

use super::{profiles, store};
use crate::i18n::{tr, trf};
use crate::state::state;
use crate::terminal::TerminalWidget;
use crate::terminal::pty::{ForegroundProcess, now_ms};
use crate::window::{self, Window};

/// Output within this window = working.
const ACTIVE_MS: u64 = 1500;
/// A burst of work at least this long, then silence = "your turn".
const TURN_MIN_MS: u64 = 3000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentState {
    Working,
    NeedsYou,
    Idle,
}

#[derive(Debug, Clone)]
pub struct Agent {
    pub terminal: glib::WeakRef<TerminalWidget>,
    pub id: u64,
    pub name: String,
    pub started: Instant,
    pub state: AgentState,
    working_since: Option<u64>,
    needs: bool,
    pub message: Option<String>,
}

impl Agent {
    pub fn label(&self) -> String {
        match self.terminal.upgrade().and_then(|t| t.profile()) {
            Some(p) if p != "Shell" => p,
            _ => {
                let mut n = self.name.clone();
                if let Some(f) = n.get_mut(0..1) {
                    f.make_ascii_uppercase();
                }
                n
            }
        }
    }
}

thread_local! {
    static AGENTS: RefCell<HashMap<u64, Agent>> = RefCell::new(HashMap::new());
}

pub fn agents() -> Vec<Agent> {
    let mut v: Vec<Agent> = AGENTS.with(|a| a.borrow().values().cloned().collect());
    v.sort_by_key(|a| a.started);
    v
}

/// Which agent (if any) a foreground process is.
pub fn match_agent(fg: &ForegroundProcess, known: &[String]) -> Option<String> {
    let base = |s: &str| {
        let b = s.rsplit('/').next().unwrap_or(s);
        b.trim_end_matches(".js").trim_end_matches(".mjs").trim_end_matches(".py").to_string()
    };
    let mut candidates = vec![fg.comm.clone()];
    if let Some(a0) = fg.argv.first() {
        candidates.push(base(a0));
    }
    // Interpreted CLIs: `node /path/codex.js`, `python -m aider`…
    if let Some(a0) = fg.argv.first().map(|a| base(a))
        && ["node", "bun", "deno", "python", "python3"].contains(&a0.as_str())
    {
        for a in fg.argv.iter().skip(1).filter(|a| !a.starts_with('-')).take(2) {
            candidates.push(base(a));
        }
    }
    candidates.into_iter().find(|c| known.iter().any(|k| k == c))
}

fn focused(t: &TerminalWidget) -> bool {
    window::window_for(t).is_some_and(|w| w.win.is_active() && w.current_terminal().as_ref() == Some(t))
}

/// Start the 1 s poll (once).
pub fn start() {
    glib::timeout_add_local(Duration::from_millis(1000), || {
        tick();
        glib::ControlFlow::Continue
    });
}

fn tick() {
    let known = store::get().agents;
    let now = now_ms();
    let mut transitions: Vec<(TerminalWidget, Option<String>)> = Vec::new();
    let terms = state().terminals();
    AGENTS.with(|a| {
        let mut map = a.borrow_mut();
        map.retain(|_, ag| ag.terminal.upgrade().is_some_and(|t| terms.contains(&t)));
        for t in &terms {
            let fg = t.foreground_process();
            let Some(name) = fg.as_ref().and_then(|fg| match_agent(fg, &known)) else {
                map.remove(&t.id());
                continue;
            };
            let ag = map.entry(t.id()).or_insert_with(|| Agent {
                terminal: t.downgrade(),
                id: t.id(),
                name: name.clone(),
                started: Instant::now(),
                state: AgentState::Idle,
                working_since: None,
                needs: false,
                message: None,
            });
            ag.name = name;
            let last = t.last_output_ms();
            let active = last > 0 && now.saturating_sub(last) < ACTIVE_MS;
            if active {
                let since = *ag.working_since.get_or_insert(now);
                if now - since >= 2000 {
                    ag.needs = false;
                    ag.message = None;
                }
            } else if let Some(since) = ag.working_since.take()
                && last.saturating_sub(since) >= TURN_MIN_MS
                && !ag.needs
            {
                ag.needs = true;
                transitions.push((t.clone(), None));
            }
            if ag.needs && focused(t) {
                ag.needs = false;
                ag.message = None;
            }
            ag.state = if ag.needs {
                AgentState::NeedsYou
            } else if active && ag.working_since.is_some_and(|s| now - s >= 1000) {
                AgentState::Working
            } else {
                AgentState::Idle
            };
        }
    });
    for (t, msg) in transitions {
        notify(&t, msg.as_deref());
    }
    update_indicators();
    super::notify_agents_changed();
}

/// Bell or OSC 9/777 from a terminal.
pub fn on_attention(t: &TerminalWidget, message: Option<&str>) {
    let tracked = AGENTS.with(|a| {
        let mut map = a.borrow_mut();
        match map.get_mut(&t.id()) {
            Some(ag) => {
                let was = ag.needs;
                ag.needs = !focused(t);
                ag.state = if ag.needs { AgentState::NeedsYou } else { ag.state };
                ag.message = if ag.needs { message.map(String::from) } else { None };
                ag.working_since = None;
                Some(was)
            }
            None => None,
        }
    });
    // Notify on the first signal (not on every repeated bell).
    let first = match tracked {
        Some(was_waiting) => !was_waiting,
        None => message.is_some(),
    };
    if first {
        notify(t, message);
    }
    update_indicators();
    super::notify_agents_changed();
}

fn notify(t: &TerminalWidget, message: Option<&str>) {
    if focused(t) {
        return;
    }
    let Some(app) = gio::Application::default() else { return };
    let label = AGENTS
        .with(|a| a.borrow().get(&t.id()).map(|ag| ag.label()))
        .or_else(|| t.profile())
        .unwrap_or_else(|| "GR3YB4RT".into());
    let project = t
        .cwd()
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
        .unwrap_or_default();
    let n = gio::Notification::new(&trf("{} needs you", &[&label]));
    let body = match message {
        Some(m) if !project.is_empty() => format!("{m} · {project}"),
        Some(m) => m.to_string(),
        None if !project.is_empty() => trf("Your turn · {}", &[&project]),
        None => tr("Your turn").to_string(),
    };
    n.set_body(Some(&body));
    n.set_default_action_and_target_value("app.focus-terminal", Some(&t.id().to_variant()));
    app.send_notification(Some(&format!("agent-{}", t.id())), &n);
}

/// Spinner on tabs with a working agent, attention dot when one needs you.
fn update_indicators() {
    let list = agents();
    for w in window::all_windows() {
        for page in w.pages() {
            let terms = crate::split::terminals_in(&page.child());
            let mine: Vec<&Agent> =
                list.iter().filter(|a| a.terminal.upgrade().is_some_and(|t| terms.contains(&t))).collect();
            let working = mine.iter().any(|a| a.state == AgentState::Working);
            let needs = mine.iter().any(|a| a.state == AgentState::NeedsYou);
            page.set_loading(working && !needs);
            if needs {
                page.set_indicator_icon(Some(&gio::ThemedIcon::new("starred-symbolic")));
                page.set_indicator_tooltip(tr("An agent needs you"));
                if w.selected_page().as_ref() != Some(&page) || !w.win.is_active() {
                    page.set_needs_attention(true);
                }
            } else if page.indicator_icon().is_some() {
                page.set_indicator_icon(None::<&gio::Icon>);
                page.set_needs_attention(false);
            }
        }
    }
}

/// Focus a terminal by id (notification click, agents list).
pub fn focus_terminal(id: u64) {
    let Some(t) = state().terminals().into_iter().find(|t| t.id() == id) else { return };
    let Some(w) = window::window_for(&t) else { return };
    w.reveal(&t);
}

// ── Panel page ──────────────────────────────────────────────────────────

pub fn page(win: &Rc<Window>) -> gtk::Widget {
    let root = gtk::Box::new(gtk::Orientation::Vertical, 8);
    let list = gtk::Box::new(gtk::Orientation::Vertical, 8);
    let empty = adw::StatusPage::builder()
        .icon_name("system-run-symbolic")
        .title(tr("No agents running"))
        .description(tr("Start Claude, Codex or any agent in a pane and it shows up here with its live state."))
        .build();
    empty.add_css_class("compact");
    root.append(&empty);
    root.append(&super::scrolled(&list));

    let fill = {
        let list = list.clone();
        let empty = empty.clone();
        let win = Rc::downgrade(win);
        move || {
            while let Some(c) = list.first_child() {
                list.remove(&c);
            }
            let all = agents();
            empty.set_visible(all.is_empty());
            let Some(_w) = win.upgrade() else { return };
            for a in all {
                list.append(&agent_row(&a));
            }
        }
    };
    fill();
    super::on_agents_changed(fill);
    root.upcast()
}

fn agent_row(a: &Agent) -> gtk::Widget {
    let btn = gtk::Button::new();
    btn.add_css_class("greybart-dev-card");
    btn.add_css_class("greybart-agent");
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    let indicator: gtk::Widget = match a.state {
        AgentState::Working => {
            let s = adw::Spinner::new();
            s.set_size_request(16, 16);
            s.upcast()
        }
        AgentState::NeedsYou => {
            let l = gtk::Label::new(Some("●"));
            l.add_css_class("greybart-agent-needs");
            l.upcast()
        }
        AgentState::Idle => {
            let l = gtk::Label::new(Some("○"));
            l.add_css_class("greybart-dev-sub");
            l.upcast()
        }
    };
    let color = a
        .terminal
        .upgrade()
        .and_then(|t| t.profile())
        .and_then(|p| profiles::find(&p))
        .map(|p| p.color);
    let titles = gtk::Box::new(gtk::Orientation::Vertical, 0);
    titles.set_hexpand(true);
    let title = gtk::Label::new(Some(&a.label()));
    title.set_xalign(0.0);
    title.add_css_class("greybart-dev-title");
    if let Some(c) = color {
        title.set_markup(&format!(
            "<span foreground=\"{c}\">●</span> {}",
            glib::markup_escape_text(&a.label())
        ));
    }
    let state = match a.state {
        AgentState::Working => tr("working"),
        AgentState::NeedsYou => tr("needs you"),
        AgentState::Idle => tr("idle"),
    };
    let mins = a.started.elapsed().as_secs() / 60;
    let project = a
        .terminal
        .upgrade()
        .and_then(|t| t.cwd())
        .map(|p| store::contract(&p))
        .unwrap_or_default();
    let mut sub = format!("{state} · {mins} min · {project}");
    if let Some(m) = &a.message {
        sub = format!("{m}\n{sub}");
    }
    let subtitle = gtk::Label::new(Some(&sub));
    subtitle.set_xalign(0.0);
    subtitle.set_wrap(true);
    subtitle.add_css_class("greybart-dev-sub");
    titles.append(&title);
    titles.append(&subtitle);
    row.append(&indicator);
    row.append(&titles);
    btn.set_child(Some(&row));
    let id = a.id;
    btn.connect_clicked(move |_| focus_terminal(id));
    btn.upcast()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fg(comm: &str, argv: &[&str]) -> ForegroundProcess {
        ForegroundProcess { pid: 1, comm: comm.into(), argv: argv.iter().map(|s| s.to_string()).collect() }
    }

    #[test]
    fn agent_matching() {
        let known: Vec<String> = store::DEFAULT_AGENTS.iter().map(|s| s.to_string()).collect();
        assert_eq!(match_agent(&fg("claude", &["claude"]), &known).as_deref(), Some("claude"));
        assert_eq!(
            match_agent(&fg("node", &["node", "/home/x/.local/share/pnpm/codex.js", "--yolo"]), &known)
                .as_deref(),
            Some("codex")
        );
        assert_eq!(match_agent(&fg("nvim", &["nvim", "."]), &known), None);
        assert_eq!(match_agent(&fg("MainThread", &["/usr/bin/ollama", "run", "x"]), &known).as_deref(), Some("ollama"));
    }
}
