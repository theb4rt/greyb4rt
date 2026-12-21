//! "Ask" chat with the local model, explain-last-command and
//! natural-language → command (typed at the prompt, never executed).

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use adw::prelude::*;
use gtk::glib;

use super::client::{self, Msg};
use crate::i18n::{Lang, lang, tr, trf};
use crate::terminal::TerminalWidget;
use crate::window::Window;

fn system_prompt() -> String {
    let language = match lang() {
        Lang::En => "English",
        Lang::Es => "Spanish",
    };
    format!(
        "You are a concise developer assistant inside GR3YB4RT, a terminal emulator on Arch Linux \
         (zsh, Wayland, GNOME, NVIDIA). Answer in {language}. Be brief and practical. Put shell \
         commands in fenced ```sh code blocks, one command per block when possible."
    )
}

const COMMAND_PROMPT: &str = "Convert the user's request into ONE shell command for zsh on Arch \
Linux. Reply with the command only: no explanation, no markdown, no code fences. If it needs \
several steps, join them with && on one line.";

/// Context gathered from a terminal for a prompt.
pub fn terminal_context(t: &TerminalWidget, last_cmd: bool, selection: bool, screen: bool) -> String {
    let mut parts = Vec::new();
    if let Some(cwd) = t.cwd() {
        let mut s = format!("Working directory: {}", cwd.display());
        if let Some(b) = crate::dev::projects::git_branch(&cwd) {
            s.push_str(&format!(" (git branch {b})"));
        }
        parts.push(s);
    }
    if last_cmd {
        match t.last_command_text(200) {
            Some((text, code)) => parts.push(format!(
                "Last command and its output (exit code {}):\n```\n{text}\n```",
                code.map(|c| c.to_string()).unwrap_or_else(|| "?".into())
            )),
            None if !screen => parts.push(format!("Terminal screen:\n```\n{}\n```", t.screen_text(60))),
            None => {}
        }
    }
    if screen {
        parts.push(format!("Terminal screen:\n```\n{}\n```", t.screen_text(60)));
    }
    if selection && let Some(sel) = t.selection_text() {
        parts.push(format!("Selected text:\n```\n{sel}\n```"));
    }
    parts.join("\n\n")
}

/// Fenced code blocks of a markdown answer.
pub fn code_blocks(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur: Option<Vec<&str>> = None;
    for line in text.lines() {
        if line.trim_start().starts_with("```") {
            match cur.take() {
                Some(lines) => out.push(lines.join("\n").trim().to_string()),
                None => cur = Some(Vec::new()),
            }
        } else if let Some(c) = cur.as_mut() {
            c.push(line);
        }
    }
    out.retain(|b| !b.is_empty());
    out
}

/// Answer text with fenced blocks removed (they get their own rows).
pub fn prose(text: &str) -> String {
    let mut out = Vec::new();
    let mut in_code = false;
    for line in text.lines() {
        if line.trim_start().starts_with("```") {
            in_code = !in_code;
            continue;
        }
        if !in_code {
            out.push(line);
        }
    }
    out.join("\n").trim().to_string()
}

/// Clean a model's "command only" answer.
pub fn clean_command(raw: &str) -> String {
    let blocks = code_blocks(raw);
    let s = blocks.first().map(String::as_str).unwrap_or(raw);
    let s = s.trim().trim_matches('`').trim();
    let s = s.strip_prefix("$ ").unwrap_or(s);
    s.to_string()
}

pub struct Chat {
    win: Weak<Window>,
    root: gtk::Box,
    header: gtk::Label,
    transcript: gtk::Box,
    scroller: gtk::ScrolledWindow,
    entry: gtk::Entry,
    send: gtk::Button,
    chip_last: gtk::ToggleButton,
    chip_sel: gtk::ToggleButton,
    chip_screen: gtk::ToggleButton,
    history: RefCell<Vec<Msg>>,
    busy: Cell<bool>,
    cancel: RefCell<Arc<AtomicBool>>,
    to_engines: RefCell<Option<Box<dyn Fn()>>>,
}

impl Chat {
    pub fn new(win: &Rc<Window>) -> Rc<Self> {
        let root = gtk::Box::new(gtk::Orientation::Vertical, 8);
        let header = gtk::Label::new(None);
        header.set_xalign(0.0);
        header.add_css_class("greybart-dev-sub");
        header.set_ellipsize(gtk::pango::EllipsizeMode::End);
        let clear = gtk::Button::from_icon_name("edit-clear-all-symbolic");
        clear.add_css_class("flat");
        clear.set_tooltip_text(Some(tr("New conversation")));
        let head = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        header.set_hexpand(true);
        head.append(&header);
        head.append(&clear);

        let transcript = gtk::Box::new(gtk::Orientation::Vertical, 8);
        transcript.set_valign(gtk::Align::Start);
        let scroller = gtk::ScrolledWindow::new();
        scroller.set_child(Some(&transcript));
        scroller.set_vexpand(true);
        scroller.set_hscrollbar_policy(gtk::PolicyType::Never);

        let quick = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        quick.set_homogeneous(true);
        let explain = gtk::Button::with_label(tr("Explain last"));
        explain.add_css_class("greybart-dev-chip");
        let cmd = gtk::Button::with_label(tr("Text → command"));
        cmd.add_css_class("greybart-dev-chip");
        quick.append(&explain);
        quick.append(&cmd);

        let chips = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let chip = |label: &str, tip: &str| {
            let b = gtk::ToggleButton::with_label(label);
            b.add_css_class("greybart-dev-toggle");
            b.set_tooltip_text(Some(tip));
            chips.append(&b);
            b
        };
        let chip_last = chip(tr("last cmd"), tr("Attach the last command and its output"));
        let chip_sel = chip(tr("selection"), tr("Attach the selected text"));
        let chip_screen = chip(tr("screen"), tr("Attach the visible screen"));

        let entry = gtk::Entry::new();
        entry.set_placeholder_text(Some(tr("Ask the local model…")));
        entry.set_hexpand(true);
        let send = gtk::Button::from_icon_name("go-up-symbolic");
        send.add_css_class("suggested-action");
        send.add_css_class("circular");
        let input = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        input.append(&entry);
        input.append(&send);

        root.append(&head);
        root.append(&scroller);
        root.append(&quick);
        root.append(&chips);
        root.append(&input);

        let chat = Rc::new(Self {
            win: Rc::downgrade(win),
            root,
            header,
            transcript,
            scroller,
            entry,
            send,
            chip_last,
            chip_sel,
            chip_screen,
            history: RefCell::new(Vec::new()),
            busy: Cell::new(false),
            cancel: RefCell::new(Arc::new(AtomicBool::new(false))),
            to_engines: RefCell::new(None),
        });
        chat.refresh_header();
        chat.welcome();

        let c = Rc::downgrade(&chat);
        chat.entry.connect_activate(move |_| {
            if let Some(c) = c.upgrade() {
                c.submit();
            }
        });
        let c = Rc::downgrade(&chat);
        chat.send.connect_clicked(move |_| {
            if let Some(c) = c.upgrade() {
                if c.busy.get() {
                    c.cancel.borrow().store(true, Ordering::Relaxed);
                } else {
                    c.submit();
                }
            }
        });
        let c = Rc::downgrade(&chat);
        clear.connect_clicked(move |_| {
            if let Some(c) = c.upgrade() {
                c.cancel.borrow().store(true, Ordering::Relaxed);
                c.history.borrow_mut().clear();
                while let Some(ch) = c.transcript.first_child() {
                    c.transcript.remove(&ch);
                }
                c.welcome();
            }
        });
        let c = Rc::downgrade(&chat);
        explain.connect_clicked(move |_| {
            if let Some(c) = c.upgrade() {
                c.explain_last();
            }
        });
        let w = Rc::downgrade(win);
        cmd.connect_clicked(move |_| {
            if let Some(w) = w.upgrade() {
                command_dialog(&w);
            }
        });
        let c = Rc::downgrade(&chat);
        crate::dev::on_changed(move || {
            if let Some(c) = c.upgrade() {
                c.refresh_header();
            }
        });
        chat
    }

    pub fn widget(&self) -> gtk::Widget {
        self.root.clone().upcast()
    }

    pub fn set_switch_to_engines(&self, f: impl Fn() + 'static) {
        *self.to_engines.borrow_mut() = Some(Box::new(f));
    }

    fn refresh_header(&self) {
        self.header.set_text(&match super::active() {
            Some((e, m)) => format!("{} · {m}", e.name),
            None => tr("No model selected").to_string(),
        });
    }

    fn welcome(&self) {
        let l = gtk::Label::new(Some(tr(
            "Local, private assistant. Attach the last command, a selection or the screen, or use “Explain last” (ctrl+alt+e) and “Text → command” (ctrl+alt+i).",
        )));
        l.set_wrap(true);
        l.set_xalign(0.0);
        l.add_css_class("greybart-dev-sub");
        self.transcript.append(&l);
    }

    fn submit(self: &Rc<Self>) {
        let text = self.entry.text().trim().to_string();
        if text.is_empty() {
            return;
        }
        self.entry.set_text("");
        let ctx = self.win.upgrade().and_then(|w| w.current_terminal()).map(|t| {
            terminal_context(&t, self.chip_last.is_active(), self.chip_sel.is_active(), self.chip_screen.is_active())
        });
        for c in [&self.chip_last, &self.chip_sel, &self.chip_screen] {
            c.set_active(false);
        }
        self.send_message(&text, ctx.filter(|c| !c.is_empty()));
    }

    /// Explain the last command of the focused terminal.
    pub fn explain_last(self: &Rc<Self>) {
        let Some(t) = self.win.upgrade().and_then(|w| w.current_terminal()) else { return };
        let ctx = terminal_context(&t, true, false, false);
        let failed = t.last_command_text(1).and_then(|(_, c)| c).is_some_and(|c| c != 0);
        let q = if failed {
            tr("The last command failed. Explain why in a few lines and give the fix.")
        } else {
            tr("Explain what the last command did and its output, briefly.")
        };
        self.send_message(q, Some(ctx));
    }

    pub fn send_message(self: &Rc<Self>, text: &str, context: Option<String>) {
        if self.busy.get() {
            return;
        }
        let Some((engine, model)) = super::active() else {
            self.bubble("system", tr("Choose an engine and a model first (Engines tab)."));
            if let Some(f) = self.to_engines.borrow().as_ref() {
                f();
            }
            return;
        };
        self.bubble("user", text);
        let content = match &context {
            Some(c) => format!("{c}\n\n{text}"),
            None => text.to_string(),
        };
        self.history.borrow_mut().push(Msg { role: "user", content });
        let mut msgs = vec![Msg { role: "system", content: system_prompt() }];
        // Keep the request small for local models.
        let hist = self.history.borrow();
        msgs.extend(hist.iter().rev().take(12).rev().cloned());
        drop(hist);

        let answer = self.bubble("assistant", "…");
        self.busy.set(true);
        self.send.set_icon_name("media-playback-stop-symbolic");
        let cancel = Arc::new(AtomicBool::new(false));
        *self.cancel.borrow_mut() = cancel.clone();
        let (tx, rx) = async_channel::unbounded::<Result<String, String>>();
        std::thread::spawn(move || {
            let res = client::chat_stream(&engine.base, &engine.api_key, &model, &msgs, |tok| {
                !cancel.load(Ordering::Relaxed) && tx.send_blocking(Ok(tok.to_string())).is_ok()
            });
            if let Err(e) = res {
                let _ = tx.send_blocking(Err(e.to_string()));
            }
        });
        let me = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let mut full = String::new();
            let mut error = None;
            while let Ok(item) = rx.recv().await {
                match item {
                    Ok(tok) => {
                        full.push_str(&tok);
                        answer.set_text(&full);
                        if let Some(c) = me.upgrade() {
                            c.scroll_end();
                        }
                    }
                    Err(e) => error = Some(e),
                }
            }
            let Some(c) = me.upgrade() else { return };
            c.busy.set(false);
            c.send.set_icon_name("go-up-symbolic");
            if let Some(e) = error {
                answer.set_text(&trf("Error: {}", &[&e]));
                answer.add_css_class("greybart-warn");
                c.history.borrow_mut().pop();
                return;
            }
            c.history.borrow_mut().push(Msg { role: "assistant", content: full.clone() });
            if !code_blocks(&full).is_empty() {
                let p = prose(&full);
                answer.set_text(&p);
                answer.set_visible(!p.is_empty());
            }
            c.add_code_actions(&full);
            c.scroll_end();
        });
    }

    fn bubble(&self, role: &str, text: &str) -> gtk::Label {
        let l = gtk::Label::new(Some(text));
        l.set_wrap(true);
        l.set_wrap_mode(gtk::pango::WrapMode::WordChar);
        l.set_xalign(0.0);
        l.set_selectable(true);
        l.add_css_class("greybart-bubble");
        l.add_css_class(&format!("greybart-bubble-{role}"));
        self.transcript.append(&l);
        self.scroll_end();
        l
    }

    /// Buttons under an answer: insert each one-line command at the prompt.
    fn add_code_actions(&self, answer: &str) {
        for block in code_blocks(answer).into_iter().take(4) {
            let one_line = !block.contains('\n');
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
            let code = gtk::Label::new(Some(&block));
            code.add_css_class("greybart-code");
            code.set_xalign(0.0);
            code.set_hexpand(true);
            code.set_wrap(true);
            code.set_selectable(true);
            row.append(&code);
            let (icon, tip) = if one_line {
                ("insert-text-symbolic", tr("Type at the prompt (does not run it)"))
            } else {
                ("edit-copy-symbolic", tr("Copy"))
            };
            let b = gtk::Button::from_icon_name(icon);
            b.add_css_class("flat");
            b.set_valign(gtk::Align::Start);
            b.set_tooltip_text(Some(tip));
            let w = self.win.clone();
            b.connect_clicked(move |b| {
                if one_line {
                    if let Some(t) = w.upgrade().and_then(|w| w.current_terminal()) {
                        t.insert_text(&block);
                        t.grab_focus();
                    }
                } else {
                    b.clipboard().set_text(&block);
                }
            });
            row.append(&b);
            self.transcript.append(&row);
        }
    }

    fn scroll_end(&self) {
        let adj = self.scroller.vadjustment();
        glib::idle_add_local_once(move || adj.set_value(adj.upper()));
    }
}

/// Natural language → one command, typed at the prompt (never executed).
pub fn command_dialog(win: &Rc<Window>) -> Option<gtk::Entry> {
    let term = win.current_terminal()?;
    let entry = gtk::Entry::new();
    entry.set_placeholder_text(Some(tr("Describe what you want, e.g. “find files over 100 MB here”")));
    entry.add_css_class("greybart-palette-entry");
    let status = gtk::Label::new(Some(&match super::active() {
        Some((e, m)) => format!("{} · {m}", e.name),
        None => tr("No model selected: open the DEV panel → Local AI").to_string(),
    }));
    status.set_xalign(0.0);
    status.set_wrap(true);
    status.add_css_class("greybart-dev-sub");
    let result = gtk::Label::new(None);
    result.add_css_class("greybart-code");
    result.set_xalign(0.0);
    result.set_wrap(true);
    result.set_selectable(true);
    result.set_visible(false);
    let note = gtk::Label::new(Some(tr("The command is typed at your prompt. Review it, then press Enter yourself.")));
    note.set_wrap(true);
    note.set_xalign(0.0);
    note.add_css_class("greybart-dev-sub");
    let content = gtk::Box::new(gtk::Orientation::Vertical, 10);
    content.set_margin_top(14);
    content.set_margin_bottom(14);
    content.set_margin_start(14);
    content.set_margin_end(14);
    content.append(&entry);
    content.append(&status);
    content.append(&result);
    content.append(&note);
    let dialog = adw::Dialog::builder().content_width(560).child(&content).build();
    dialog.add_css_class("greybart-palette");

    let d = dialog.downgrade();
    let tw = term.downgrade();
    entry.connect_activate(move |e| {
        let q = e.text().trim().to_string();
        if q.is_empty() {
            return;
        }
        let Some((engine, model)) = super::active() else { return };
        e.set_sensitive(false);
        status.set_text(tr("Thinking…"));
        let ctx = tw.upgrade().map(|t| terminal_context(&t, false, false, false)).unwrap_or_default();
        let msgs = vec![
            Msg { role: "system", content: COMMAND_PROMPT.to_string() },
            Msg { role: "user", content: format!("{ctx}\n\nRequest: {q}") },
        ];
        let (tx, rx) = async_channel::bounded::<Result<String, String>>(1);
        std::thread::spawn(move || {
            let mut out = String::new();
            let r = client::chat_stream(&engine.base, &engine.api_key, &model, &msgs, |t| {
                out.push_str(t);
                true
            });
            let _ = tx.send_blocking(r.map(|_| out).map_err(|e| e.to_string()));
        });
        let (d, tw, status, result, e) = (d.clone(), tw.clone(), status.clone(), result.clone(), e.clone());
        glib::spawn_future_local(async move {
            let Ok(res) = rx.recv().await else { return };
            e.set_sensitive(true);
            match res {
                Ok(raw) => {
                    let cmd = clean_command(&raw);
                    if !cmd.is_empty() && !cmd.contains('\n') {
                        if let Some(t) = tw.upgrade() {
                            t.insert_text(&cmd);
                            t.grab_focus();
                        }
                        if let Some(d) = d.upgrade() {
                            d.close();
                        }
                    } else {
                        // Multi-line: show it, don't type it.
                        status.set_text(tr("Several lines: review and copy it yourself."));
                        result.set_text(&cmd);
                        result.set_visible(true);
                    }
                }
                Err(err) => status.set_text(&trf("Error: {}", &[&err])),
            }
        });
    });
    dialog.present(Some(&win.win));
    entry.grab_focus();
    Some(entry)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_block_extraction() {
        let a = "Use this:\n```sh\nfind . -size +100M\n```\nor\n```\nls -la\nwc -l\n```";
        assert_eq!(code_blocks(a), ["find . -size +100M", "ls -la\nwc -l"]);
        assert_eq!(prose(a), "Use this:\nor");
    }

    #[test]
    fn command_cleaning() {
        assert_eq!(clean_command("```bash\ndu -sh *\n```"), "du -sh *");
        assert_eq!(clean_command("`git status`"), "git status");
        assert_eq!(clean_command("$ ls -la\n"), "ls -la");
    }
}
