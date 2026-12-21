//! DEV mode: a right-side panel with launch profiles, an AI agent monitor,
//! local AI (Ollama / LM Studio / llama.cpp / custom) and project workspaces.

pub mod agents;
pub mod ai;
pub mod profiles;
pub mod projects;
pub mod store;

use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use gtk::{gio, glib};

use crate::i18n::tr;
use crate::window::Window;

thread_local! {
    static CHANGED: RefCell<Vec<Rc<dyn Fn()>>> = RefCell::new(Vec::new());
    static AGENTS_CHANGED: RefCell<Vec<Rc<dyn Fn()>>> = RefCell::new(Vec::new());
}

/// Run `f` whenever dev.toml changes (profiles, engines, workspaces…).
pub fn on_changed(f: impl Fn() + 'static) {
    CHANGED.with(|c| c.borrow_mut().push(Rc::new(f)));
}

pub fn notify_changed() {
    let list = CHANGED.with(|c| c.borrow().clone());
    for f in list {
        f();
    }
}

pub fn on_agents_changed(f: impl Fn() + 'static) {
    AGENTS_CHANGED.with(|c| c.borrow_mut().push(Rc::new(f)));
}

pub fn notify_agents_changed() {
    let list = AGENTS_CHANGED.with(|c| c.borrow().clone());
    for f in list {
        f();
    }
}

/// Run blocking work on a thread pool, then `then` on the main loop.
pub fn run_blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static, then: impl FnOnce(T) + 'static) {
    let handle = gio::spawn_blocking(f);
    glib::spawn_future_local(async move {
        if let Ok(v) = handle.await {
            then(v);
        }
    });
}

pub fn scrolled(child: &impl IsA<gtk::Widget>) -> gtk::ScrolledWindow {
    let s = gtk::ScrolledWindow::new();
    s.set_child(Some(child));
    s.set_vexpand(true);
    s.set_hscrollbar_policy(gtk::PolicyType::Never);
    s
}

/// App-wide setup: agent monitor + dev.toml hot reload.
pub fn init() {
    let _ = store::get();
    agents::start();
    if let Some(path) = store::path() {
        let file = gio::File::for_path(&path);
        if let Ok(monitor) = file.monitor_file(gio::FileMonitorFlags::NONE, gio::Cancellable::NONE) {
            monitor.connect_changed(|_, _, _, ev| {
                if matches!(ev, gio::FileMonitorEvent::ChangesDoneHint | gio::FileMonitorEvent::Created)
                    && !crate::config::recently_self_written()
                    && (store::reload() || store::error().is_some())
                {
                    notify_changed();
                }
            });
            std::mem::forget(monitor);
        }
    }
}

/// The DEV sidebar of one window.
pub struct DevPanel {
    pub root: gtk::Box,
    stack: adw::ViewStack,
    pub chat: Rc<ai::ask::Chat>,
}

impl DevPanel {
    pub fn build(win: &Rc<Window>) -> Rc<Self> {
        let stack = adw::ViewStack::new();
        stack.set_vexpand(true);
        let chat = ai::ask::Chat::new(win);
        let pages: [(&str, &str, &str, gtk::Widget); 4] = [
            ("profiles", tr("Profiles"), "system-users-symbolic", profiles::page(win)),
            ("agents", tr("Agents"), "system-run-symbolic", agents::page(win)),
            ("ai", tr("Local AI"), "starred-symbolic", ai::page(win, &chat)),
            ("projects", tr("Projects"), "folder-symbolic", projects::page(win)),
        ];
        for (name, title, icon, w) in pages {
            w.set_margin_start(12);
            w.set_margin_end(12);
            w.set_margin_bottom(12);
            stack.add_titled_with_icon(&w, Some(name), title, icon);
        }
        let switcher = adw::ViewSwitcher::new();
        switcher.set_stack(Some(&stack));
        switcher.set_policy(adw::ViewSwitcherPolicy::Narrow);

        let brand = gtk::Label::new(Some("</> DEV"));
        brand.add_css_class("greyb4rt-dev-brand");
        brand.set_xalign(0.0);
        brand.set_hexpand(true);
        let close = gtk::Button::from_icon_name("window-close-symbolic");
        close.add_css_class("flat");
        close.add_css_class("circular");
        let w = Rc::downgrade(win);
        close.connect_clicked(move |_| {
            if let Some(w) = w.upgrade() {
                w.set_dev_panel_visible(false);
            }
        });
        let head = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        head.set_margin_top(10);
        head.set_margin_start(14);
        head.set_margin_end(8);
        head.append(&brand);
        head.append(&close);

        let root = gtk::Box::new(gtk::Orientation::Vertical, 8);
        root.add_css_class("greyb4rt-dev");
        root.append(&head);
        // dev.toml syntax error: say so, and that nothing will be overwritten.
        let banner = adw::Banner::new("");
        let refresh_banner = {
            let banner = banner.clone();
            move || match store::error() {
                Some(e) => {
                    banner.set_title(&crate::i18n::trf(
                        "dev.toml has an error (not saved until fixed): {}",
                        &[&e.lines().next().unwrap_or("")],
                    ));
                    banner.set_revealed(true);
                }
                None => banner.set_revealed(false),
            }
        };
        refresh_banner();
        on_changed(refresh_banner);
        root.append(&banner);
        root.append(&switcher);
        root.append(&stack);
        if let Ok(p) = std::env::var("GREYB4RT_DEBUG_DEV_PAGE") {
            stack.set_visible_child_name(&p);
        }
        Rc::new(Self { root, stack, chat })
    }

    pub fn show_page(&self, name: &str) {
        self.stack.set_visible_child_name(name);
    }
}
