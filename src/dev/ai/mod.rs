//! Local AI: one tab, many engines (Ollama, LM Studio, llama.cpp, custom).

pub mod ask;
pub mod client;
pub mod engines;

use std::rc::Rc;

use adw::prelude::*;
use gtk::glib;

use super::store;
use crate::i18n::{tr, trf};
use crate::window::Window;
use engines::{Engine, Kind, Status};

/// The engine + model chosen in the panel.
pub fn active() -> Option<(Engine, String)> {
    let ai = store::get().ai;
    let e = engines::find(&ai.engine)?;
    (!ai.model.is_empty()).then_some((e, ai.model))
}

pub fn set_active(engine: &str, model: &str) {
    store::update(|c| {
        c.ai.engine = engine.to_string();
        c.ai.model = model.to_string();
    });
    super::notify_changed();
}

/// Chat + Engines, switched with a segmented toggle.
pub fn page(win: &Rc<Window>, chat: &Rc<ask::Chat>) -> gtk::Widget {
    let root = gtk::Box::new(gtk::Orientation::Vertical, 8);
    let toggle = adw::ToggleGroup::new();
    toggle.add_css_class("round");
    toggle.set_halign(gtk::Align::Center);
    toggle.add(adw::Toggle::builder().name("chat").label(tr("Chat")).build());
    toggle.add(adw::Toggle::builder().name("engines").label(tr("Engines")).build());
    let stack = gtk::Stack::new();
    stack.set_transition_type(gtk::StackTransitionType::Crossfade);
    stack.set_vexpand(true);
    stack.add_named(&chat.widget(), Some("chat"));
    stack.add_named(&engines_view(win), Some("engines"));
    let s = stack.clone();
    toggle.connect_active_name_notify(move |t| {
        if let Some(n) = t.active_name() {
            s.set_visible_child_name(&n);
        }
    });
    // Nothing chosen yet: start on the engines view.
    if active().is_none() {
        toggle.set_active_name(Some("engines"));
        stack.set_visible_child_name("engines");
    } else {
        toggle.set_active_name(Some("chat"));
    }
    chat.set_switch_to_engines({
        let t = toggle.downgrade();
        move || {
            if let Some(t) = t.upgrade() {
                t.set_active_name(Some("engines"));
            }
        }
    });
    root.append(&toggle);
    root.append(&stack);
    root.upcast()
}

fn engines_view(win: &Rc<Window>) -> gtk::Widget {
    let root = gtk::Box::new(gtk::Orientation::Vertical, 8);
    let gpu = gtk::Label::new(None);
    gpu.set_xalign(0.0);
    gpu.add_css_class("greybart-dev-sub");
    let list = gtk::Box::new(gtk::Orientation::Vertical, 8);
    let refresh = gtk::Button::from_icon_name("view-refresh-symbolic");
    refresh.add_css_class("flat");
    refresh.set_tooltip_text(Some(tr("Refresh")));
    let head = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    gpu.set_hexpand(true);
    head.append(&gpu);
    head.append(&refresh);

    let add = gtk::Button::with_label(tr("Add endpoint"));
    add.add_css_class("greybart-dev-action");

    root.append(&head);
    root.append(&super::scrolled(&list));
    root.append(&add);

    let probe_all: Rc<dyn Fn()> = {
        let list = list.clone();
        let gpu = gpu.clone();
        let win = Rc::downgrade(win);
        Rc::new(move || {
            let engines = engines::all();
            // Placeholders while probing (each probe is ≤ 300 ms when offline).
            while let Some(c) = list.first_child() {
                list.remove(&c);
            }
            let spinner = adw::Spinner::new();
            spinner.set_size_request(24, 24);
            list.append(&spinner);
            let list = list.clone();
            let gpu = gpu.clone();
            let win = win.clone();
            super::run_blocking(
                move || {
                    let st: Vec<(Engine, Status)> =
                        engines.into_iter().map(|e| { let s = engines::probe(&e); (e, s) }).collect();
                    (st, client::gpu_memory())
                },
                move |(statuses, mem)| {
                    gpu.set_text(&match mem {
                        Some((used, total)) => trf(
                            "GPU memory · {} / {} GB used",
                            &[&format!("{:.1}", used as f64 / 1024.0), &format!("{:.1}", total as f64 / 1024.0)],
                        ),
                        None => String::new(),
                    });
                    while let Some(c) = list.first_child() {
                        list.remove(&c);
                    }
                    let Some(w) = win.upgrade() else { return };
                    for (e, s) in statuses {
                        list.append(&engine_card(&w, &e, &s));
                    }
                },
            );
        })
    };
    probe_all();
    let p = probe_all.clone();
    refresh.connect_clicked(move |_| p());
    let p = probe_all.clone();
    super::on_changed(move || p());
    let w = Rc::downgrade(win);
    add.connect_clicked(move |_| {
        if let Some(w) = w.upgrade() {
            custom_dialog(&w);
        }
    });
    root.upcast()
}

fn engine_card(win: &Rc<Window>, e: &Engine, s: &Status) -> gtk::Widget {
    let card = gtk::Box::new(gtk::Orientation::Vertical, 6);
    card.add_css_class("greybart-dev-card");
    let active = store::get().ai;
    let is_active_engine = active.engine == e.id;
    if is_active_engine && s.online {
        card.add_css_class("selected");
    }

    let head = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let dot = gtk::Label::new(Some("●"));
    dot.add_css_class(if s.online { "greybart-online" } else { "greybart-offline" });
    let title = gtk::Label::new(Some(&e.name));
    title.add_css_class("greybart-dev-title");
    title.set_xalign(0.0);
    title.set_hexpand(true);
    let meta = gtk::Label::new(Some(&match (&s.version, s.online) {
        (Some(v), true) => format!("v{v}"),
        (None, true) => tr("online").to_string(),
        _ => tr("offline").to_string(),
    }));
    meta.add_css_class("greybart-dev-sub");
    head.append(&dot);
    head.append(&title);
    head.append(&meta);
    if e.kind == Kind::Custom {
        let del = gtk::Button::from_icon_name("user-trash-symbolic");
        del.add_css_class("flat");
        let name = e.name.clone();
        del.connect_clicked(move |_| {
            store::update(|c| c.ai.custom.retain(|x| x.name != name));
            super::notify_changed();
        });
        head.append(&del);
    }
    card.append(&head);

    let url = gtk::Label::new(Some(&e.base));
    url.set_xalign(0.0);
    url.add_css_class("greybart-dev-sub");
    card.append(&url);
    if !e.is_local() {
        let warn = gtk::Label::new(Some(tr("⚠ Not local: prompts leave this machine")));
        warn.set_xalign(0.0);
        warn.set_wrap(true);
        warn.add_css_class("greybart-warn");
        card.append(&warn);
    }
    if let Some(err) = &s.error {
        let l = gtk::Label::new(Some(err));
        l.set_xalign(0.0);
        l.set_wrap(true);
        l.add_css_class("greybart-warn");
        card.append(&l);
    }

    if !s.online {
        match e.kind {
            Kind::Ollama => {
                let installed = super::profiles::find_in_path("ollama").is_some();
                if installed {
                    let b = gtk::Button::with_label(tr("Start Ollama"));
                    b.add_css_class("greybart-dev-chip");
                    let w = Rc::downgrade(win);
                    b.connect_clicked(move |b| {
                        b.set_sensitive(false);
                        let res = engines::start_ollama();
                        if let Some(w) = w.upgrade() {
                            match res {
                                Ok(()) => w.toast(tr("Starting Ollama…")),
                                Err(e) => w.toast(&trf("Could not start Ollama: {}", &[&e])),
                            }
                        }
                        // Give the server a moment, then re-probe.
                        glib::timeout_add_local_once(std::time::Duration::from_millis(1800), super::notify_changed);
                    });
                    card.append(&b);
                } else {
                    card.append(&hint(tr("Install: sudo pacman -S ollama (or ollama-cuda)")));
                }
            }
            Kind::LmStudio => card.append(&hint(tr("Open LM Studio → Developer → Start server"))),
            Kind::LlamaCpp => card.append(&hint("llama-server -m model.gguf --port 8080")),
            Kind::Custom => {}
        }
        return card.upcast();
    }

    // Models: pick one to make it active.
    for m in &s.models {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let chosen = is_active_engine && active.model == m.name;
        let pick = gtk::CheckButton::new();
        pick.set_active(chosen);
        pick.set_can_focus(false);
        let mut label = m.name.clone();
        if let Some(sz) = m.size {
            label.push_str(&format!("  ·  {}", engines::human_size(sz)));
        }
        if let Some((_, vram)) = s.loaded.iter().find(|(n, _)| n == &m.name) {
            label.push_str(&format!("  ·  {} {}", tr("in VRAM"), engines::human_size(*vram)));
        }
        let l = gtk::Label::new(Some(&label));
        l.set_xalign(0.0);
        l.set_hexpand(true);
        l.set_ellipsize(gtk::pango::EllipsizeMode::End);
        let b = gtk::Button::new();
        let inner = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        inner.append(&pick);
        inner.append(&l);
        b.set_child(Some(&inner));
        b.add_css_class("flat");
        b.set_hexpand(true);
        let (eid, mname) = (e.id.clone(), m.name.clone());
        b.connect_clicked(move |_| set_active(&eid, &mname));
        row.append(&b);
        if e.kind == Kind::Ollama {
            let run = gtk::Button::from_icon_name("utilities-terminal-symbolic");
            run.add_css_class("flat");
            run.set_tooltip_text(Some(tr("Chat in a terminal tab")));
            let w = Rc::downgrade(win);
            let mname = m.name.clone();
            run.connect_clicked(move |_| {
                if let Some(w) = w.upgrade() {
                    w.new_tab(crate::terminal::LaunchOptions {
                        initial_input: Some(format!("ollama run {mname}")),
                        working_directory: w.current_terminal().and_then(|t| t.cwd()),
                        ..Default::default()
                    });
                }
            });
            row.append(&run);
        }
        card.append(&row);
    }

    if e.kind == Kind::Ollama {
        let missing: Vec<_> =
            engines::SUGGESTED.iter().filter(|(n, _)| !s.models.iter().any(|m| m.name == *n)).collect();
        if !missing.is_empty() {
            let exp = gtk::Expander::new(Some(if s.models.is_empty() {
                tr("No models yet: download one (fits 8 GB)")
            } else {
                tr("Download more models")
            }));
            exp.set_expanded(s.models.is_empty());
            let col = gtk::Box::new(gtk::Orientation::Vertical, 4);
            for (name, desc) in missing {
                col.append(&pull_row(win, &e.base, name, desc));
            }
            exp.set_child(Some(&col));
            card.append(&exp);
        }
    }
    card.upcast()
}

fn hint(text: &str) -> gtk::Label {
    let l = gtk::Label::new(Some(text));
    l.set_xalign(0.0);
    l.set_wrap(true);
    l.set_selectable(true);
    l.add_css_class("greybart-dev-sub");
    l
}

fn pull_row(win: &Rc<Window>, base: &str, name: &str, desc: &str) -> gtk::Widget {
    let col = gtk::Box::new(gtk::Orientation::Vertical, 2);
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let l = gtk::Label::new(Some(&format!("{name}  ·  {desc}")));
    l.set_xalign(0.0);
    l.set_hexpand(true);
    l.set_ellipsize(gtk::pango::EllipsizeMode::End);
    let b = gtk::Button::from_icon_name("folder-download-symbolic");
    b.add_css_class("flat");
    b.set_tooltip_text(Some(tr("Download")));
    row.append(&l);
    row.append(&b);
    let bar = gtk::ProgressBar::new();
    bar.set_visible(false);
    bar.set_show_text(true);
    col.append(&row);
    col.append(&bar);
    let (base, name) = (base.to_string(), name.to_string());
    let w = Rc::downgrade(win);
    b.connect_clicked(move |b| {
        b.set_sensitive(false);
        bar.set_visible(true);
        bar.set_text(Some(tr("starting…")));
        let (tx, rx) = async_channel::unbounded::<(String, Option<f64>)>();
        let (base, name2) = (base.clone(), name.clone());
        let handle = std::thread::spawn(move || {
            client::ollama_pull(&base, &name2, |status, frac| tx.send_blocking((status.to_string(), frac)).is_ok())
        });
        let bar = bar.clone();
        let w = w.clone();
        let name = name.clone();
        glib::spawn_future_local(async move {
            while let Ok((status, frac)) = rx.recv().await {
                if let Some(f) = frac {
                    bar.set_fraction(f);
                }
                bar.set_text(Some(&status));
            }
            let res = handle.join().unwrap_or_else(|_| Err(anyhow::anyhow!("crashed")));
            if let Some(w) = w.upgrade() {
                match res {
                    Ok(()) => {
                        w.toast(&trf("Downloaded {}", &[&name]));
                        let ai = store::get().ai;
                        if ai.model.is_empty() {
                            set_active("ollama", &name);
                        } else {
                            super::notify_changed();
                        }
                    }
                    Err(e) => w.toast(&trf("Download failed: {}", &[&e])),
                }
            }
        });
    });
    col.upcast()
}

fn custom_dialog(win: &Rc<Window>) {
    let name = adw::EntryRow::builder().title(tr("Name")).build();
    let url = adw::EntryRow::builder().title(tr("Base URL (e.g. http://127.0.0.1:8000)")).build();
    let key = adw::PasswordEntryRow::builder().title(tr("API key (optional)")).build();
    let group = adw::PreferencesGroup::new();
    group.set_description(Some(tr("Any OpenAI-compatible server: vLLM, LocalAI, Jan, a box on your LAN…")));
    group.add(&name);
    group.add(&url);
    group.add(&key);
    let save = gtk::Button::with_label(tr("Save"));
    save.add_css_class("suggested-action");
    let content = gtk::Box::new(gtk::Orientation::Vertical, 14);
    content.set_margin_top(18);
    content.set_margin_bottom(18);
    content.set_margin_start(18);
    content.set_margin_end(18);
    content.append(&group);
    content.append(&save);
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_content(Some(&content));
    let dialog = adw::Dialog::builder().title(tr("Add endpoint")).content_width(460).child(&toolbar).build();
    let d = dialog.downgrade();
    save.connect_clicked(move |_| {
        let (n, u) = (name.text().trim().to_string(), url.text().trim().to_string());
        if n.is_empty() || !u.starts_with("http") {
            return;
        }
        store::update(|c| {
            c.ai.custom.retain(|x| x.name != n);
            c.ai.custom.push(store::CustomEngine { name: n.clone(), url: u.clone(), api_key: key.text().to_string() });
        });
        super::notify_changed();
        if let Some(d) = d.upgrade() {
            d.close();
        }
    });
    dialog.present(Some(&win.win));
}
