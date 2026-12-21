//! Main window: header bar, tabs (bottom), split panes, shortcuts.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use alacritty_terminal::grid::Scroll;
use gtk::{gio, glib};

use crate::config::Config;
use crate::i18n::{tr, trf};
use crate::keybinds::Action;
use crate::split;
use crate::state::state;
use crate::terminal::{LaunchOptions, TerminalWidget};

pub struct Window {
    pub win: adw::ApplicationWindow,
    tab_view: adw::TabView,
    toolbar: adw::ToolbarView,
    title: adw::WindowTitle,
    pill: gtk::Button,
    new_tab_btn: gtk::Button,
    cc_btn: gtk::MenuButton,
    logo: gtk::Image,
    dev_btn: gtk::ToggleButton,
    dev_split: adw::OverlaySplitView,
    dev: RefCell<Option<Rc<crate::dev::DevPanel>>>,
    toasts: adw::ToastOverlay,
    shortcuts: RefCell<Option<gtk::ShortcutController>>,
    last_focused: RefCell<glib::WeakRef<TerminalWidget>>,
    /// Last focused terminal per tab root (drives each tab's title).
    page_focus: RefCell<Vec<(glib::WeakRef<gtk::Box>, glib::WeakRef<TerminalWidget>)>>,
    pub quick: bool,
    closing: Cell<bool>,
}

thread_local! {
    static WINDOWS: RefCell<Vec<Rc<Window>>> = const { RefCell::new(Vec::new()) };
}

pub fn all_windows() -> Vec<Rc<Window>> {
    WINDOWS.with(|w| w.borrow().clone())
}

pub fn quick_window() -> Option<Rc<Window>> {
    all_windows().into_iter().find(|w| w.quick)
}

impl Window {
    pub fn new(app: &adw::Application, launch: LaunchOptions, quick: bool) -> Rc<Self> {
        let this = Self::build(app, quick);
        this.new_tab(launch);
        this
    }

    /// A window without tabs (session restore fills it).
    pub fn new_empty(app: &adw::Application) -> Rc<Self> {
        Self::build(app, false)
    }

    pub fn select_tab(&self, index: usize) {
        if (index as i32) < self.tab_view.n_pages() {
            self.tab_view.set_selected_page(&self.tab_view.nth_page(index as i32));
        }
    }

    fn build(app: &adw::Application, quick: bool) -> Rc<Self> {
        let win = adw::ApplicationWindow::new(app);
        win.add_css_class("greyb4rt");
        win.set_title(Some("GR3YB4RT"));
        win.set_icon_name(Some(crate::APP_ID));

        let tab_view = adw::TabView::new();
        tab_view.set_vexpand(true);
        let tab_bar = adw::TabBar::new();
        tab_bar.set_view(Some(&tab_view));
        tab_bar.set_autohide(true);
        tab_bar.add_css_class("greyb4rt-chrome");

        let title = adw::WindowTitle::new("GR3YB4RT", "");
        let header = adw::HeaderBar::new();
        header.add_css_class("greyb4rt-chrome");

        // Center: a clickable "command pill" showing title + cwd. Opens the palette.
        let pill = gtk::Button::new();
        pill.add_css_class("greyb4rt-command-pill");
        let pill_box = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let bolt = gtk::Label::new(Some("\u{f0e7}"));
        bolt.add_css_class("greyb4rt-pill-glyph");
        let kbd = gtk::Label::new(Some("ctrl ⇧ space"));
        kbd.add_css_class("greyb4rt-pill-kbd");
        pill_box.append(&bolt);
        pill_box.append(&title);
        pill_box.append(&kbd);
        pill.set_child(Some(&pill_box));
        header.set_title_widget(Some(&pill));

        let new_tab_btn = gtk::Button::from_icon_name("tab-new-symbolic");
        new_tab_btn.add_css_class("greyb4rt-header-btn");
        new_tab_btn.set_action_name(Some("win.new-tab"));
        header.pack_start(&new_tab_btn);

        // Right: Control Center (built fresh on every open).
        let cc_btn = gtk::MenuButton::new();
        let logo = gtk::Image::new();
        logo.set_pixel_size(24);
        logo.add_css_class("greyb4rt-logo");
        if let Some(t) = crate::logo::header_texture() {
            logo.set_paintable(Some(&t));
        }
        cc_btn.set_child(Some(&logo));
        cc_btn.add_css_class("greyb4rt-cc-button");
        header.pack_end(&cc_btn);

        // DEV panel toggle, neon monogram style.
        let dev_btn = gtk::ToggleButton::new();
        let dev_label = gtk::Label::new(Some("</>"));
        dev_label.add_css_class("greyb4rt-monogram");
        dev_btn.set_child(Some(&dev_label));
        dev_btn.add_css_class("greyb4rt-dev-button");
        header.pack_end(&dev_btn);

        let dev_split = adw::OverlaySplitView::new();
        dev_split.set_sidebar_position(gtk::PackType::End);
        dev_split.set_show_sidebar(false);
        dev_split.set_min_sidebar_width(340.0);
        dev_split.set_max_sidebar_width(440.0);
        dev_split.set_sidebar_width_fraction(0.32);
        dev_split.set_content(Some(&tab_view));

        let toolbar = adw::ToolbarView::new();
        toolbar.set_top_bar_style(adw::ToolbarStyle::Flat);
        toolbar.set_bottom_bar_style(adw::ToolbarStyle::Flat);
        toolbar.add_top_bar(&header);
        let tabs_bottom = state().config.borrow().tabs_at_bottom;
        if tabs_bottom {
            toolbar.add_bottom_bar(&tab_bar);
        } else {
            toolbar.add_top_bar(&tab_bar);
        }
        toolbar.set_content(Some(&dev_split));

        let toasts = adw::ToastOverlay::new();
        toasts.set_child(Some(&toolbar));
        win.set_content(Some(&toasts));

        let this = Rc::new(Self {
            win,
            tab_view,
            toolbar,
            title,
            pill,
            new_tab_btn,
            cc_btn,
            logo,
            dev_btn,
            dev_split,
            dev: RefCell::new(None),
            toasts,
            shortcuts: RefCell::new(None),
            last_focused: RefCell::new(glib::WeakRef::new()),
            page_focus: RefCell::new(Vec::new()),
            quick,
            closing: Cell::new(false),
        });

        if quick {
            this.win.add_css_class("quick");
            this.toolbar.set_reveal_top_bars(false);
        }

        let weak = Rc::downgrade(&this);
        this.cc_btn.set_create_popup_func(move |btn| {
            if let Some(w) = weak.upgrade() {
                btn.set_popover(Some(&crate::control_center::build(&w)));
            }
        });
        let weak = Rc::downgrade(&this);
        this.dev_btn.connect_toggled(move |b| {
            if let Some(w) = weak.upgrade() {
                w.set_dev_panel_visible(b.is_active());
            }
        });
        let weak = Rc::downgrade(&this);
        this.dev_split.connect_show_sidebar_notify(move |s| {
            if let Some(w) = weak.upgrade()
                && w.dev_btn.is_active() != s.shows_sidebar()
            {
                w.dev_btn.set_active(s.shows_sidebar());
            }
        });
        let weak = Rc::downgrade(&this);
        this.pill.connect_clicked(move |_| {
            if let Some(w) = weak.upgrade() {
                crate::palette::show(&w);
            }
        });
        this.refresh_chrome();
        this.setup_actions();
        this.install_shortcuts();
        this.connect_signals();
        WINDOWS.with(|w| w.borrow_mut().push(this.clone()));
        this
    }

    fn connect_signals(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        self.tab_view.connect_n_pages_notify(move |tv| {
            if tv.n_pages() == 0
                && let Some(w) = weak.upgrade()
                && !w.closing.get()
            {
                if w.quick {
                    // Keep the quick terminal around: hide and respawn a tab.
                    w.win.set_visible(false);
                    w.new_tab(LaunchOptions::default());
                } else {
                    w.win.close();
                }
            }
        });

        // Remember closed tabs for ctrl+alt+z.
        let weak = Rc::downgrade(self);
        self.tab_view.connect_close_page(move |_, page| {
            if let Some(w) = weak.upgrade()
                && !w.closing.get()
                && let Ok(root) = page.child().downcast::<gtk::Box>()
                && let Some(tab) = crate::session::capture_tab(&root, &page.title())
            {
                crate::session::remember_closed(tab);
            }
            glib::Propagation::Proceed
        });

        let weak = Rc::downgrade(self);
        self.tab_view.connect_selected_page_notify(move |tv| {
            let Some(w) = weak.upgrade() else { return };
            if let Some(page) = tv.selected_page() {
                page.set_needs_attention(false);
                let terms = split::terminals_in(&page.child());
                let last = w.last_focused.borrow().upgrade();
                let t = last.filter(|l| terms.contains(l)).or_else(|| terms.into_iter().next());
                if let Some(t) = t {
                    split::focus_later(&t);
                    w.update_title(&t);
                }
            }
        });

        let weak = Rc::downgrade(self);
        self.win.connect_close_request(move |_| {
            if let Some(w) = weak.upgrade() {
                crate::session::on_window_closing(&w);
                w.closing.set(true);
                WINDOWS.with(|ws| ws.borrow_mut().retain(|x| !Rc::ptr_eq(x, &w)));
            }
            glib::Propagation::Proceed
        });

        if self.quick {
            let weak = Rc::downgrade(self);
            self.win.connect_is_active_notify(move |win| {
                let autohide = state().config.borrow().quick_terminal_autohide;
                if autohide && !win.is_active() && weak.upgrade().is_some() {
                    win.set_visible(false);
                }
            });
        }
    }

    pub fn toast(&self, msg: &str) {
        let t = adw::Toast::new(msg);
        t.set_timeout(4);
        self.toasts.add_toast(t);
    }

    // ── Terminals ──────────────────────────────────────────────────────

    fn wire_terminal(self: &Rc<Self>, term: &TerminalWidget) {
        let weak = Rc::downgrade(self);
        term.connect_local("title-changed", false, move |args| {
            let t: TerminalWidget = args[0].get().ok()?;
            weak.upgrade()?.on_title(&t);
            None
        });
        let weak = Rc::downgrade(self);
        term.connect_local("cwd-changed", false, move |args| {
            let t: TerminalWidget = args[0].get().ok()?;
            weak.upgrade()?.on_title(&t);
            None
        });
        let weak = Rc::downgrade(self);
        term.connect_local("child-exited", false, move |args| {
            let t: TerminalWidget = args[0].get().ok()?;
            weak.upgrade()?.close_terminal(&t);
            None
        });
        let weak = Rc::downgrade(self);
        term.connect_local("bell", false, move |args| {
            let t: TerminalWidget = args[0].get().ok()?;
            let w = weak.upgrade()?;
            crate::dev::agents::on_attention(&t, None);
            if let Some(page) = w.page_of(&t)
                && w.tab_view.selected_page().as_ref() != Some(&page)
            {
                page.set_needs_attention(true);
            }
            None
        });
        term.connect_local("notification", false, move |args| {
            let t: TerminalWidget = args[0].get().ok()?;
            let text: String = args[1].get().ok()?;
            crate::dev::agents::on_attention(&t, Some(&text));
            None
        });
        let weak = Rc::downgrade(self);
        term.connect_local("hint-open", false, move |args| {
            let target: String = args[1].get().ok()?;
            weak.upgrade()?.open_target(&target);
            None
        });
        let weak = Rc::downgrade(self);
        term.connect_local("command-finished", false, move |args| {
            let t: TerminalWidget = args[0].get().ok()?;
            let code: i32 = args[1].get().ok()?;
            let secs: u64 = args[2].get().ok()?;
            weak.upgrade()?.on_command_finished(&t, code, secs);
            None
        });
        let focus = gtk::EventControllerFocus::new();
        let weak = Rc::downgrade(self);
        let tw = term.downgrade();
        focus.connect_enter(move |_| {
            if let (Some(w), Some(t)) = (weak.upgrade(), tw.upgrade()) {
                w.last_focused.borrow().set(Some(&t));
                if let Some(root) = split::root_of(&t) {
                    let mut pf = w.page_focus.borrow_mut();
                    pf.retain(|(r, _)| r.upgrade().is_some_and(|r| r != root));
                    pf.push((root.downgrade(), t.downgrade()));
                }
                w.update_title(&t);
                // Other panes redraw to apply the unfocused-split dim.
                if let Some(root) = split::root_of(&t) {
                    for o in split::terminals_in(&root) {
                        o.queue_draw();
                    }
                }
            }
        });
        term.add_controller(focus);
    }

    fn page_of(&self, t: &TerminalWidget) -> Option<adw::TabPage> {
        let root = split::root_of(t)?;
        Some(self.tab_view.page(&root))
    }

    fn display_title(t: &TerminalWidget) -> String {
        let title = t.title();
        let title = if !title.is_empty() {
            title
        } else {
            t.cwd().map(|p| shorten_home(&p)).unwrap_or_else(|| "GR3YB4RT".to_string())
        };
        match crate::dev::profiles::title_prefix(t) {
            Some(prefix) => format!("{prefix}{title}"),
            None => title,
        }
    }

    /// Re-render every tab title (profile renamed / recolored).
    pub fn refresh_titles(&self) {
        for page in self.pages() {
            if let Some(root) = page.child().downcast_ref::<gtk::Box>()
                && let Some(t) = self.page_terminal(root)
            {
                page.set_title(&Self::display_title(&t));
            }
        }
        if let Some(t) = self.current_terminal() {
            self.update_title(&t);
        }
    }

    pub fn page_title(&self, root: &gtk::Box) -> Option<String> {
        let page = self.tab_view.page(root);
        Some(page.title().to_string())
    }

    pub fn pages(&self) -> Vec<adw::TabPage> {
        (0..self.tab_view.n_pages()).map(|i| self.tab_view.nth_page(i)).collect()
    }

    pub fn selected_page(&self) -> Option<adw::TabPage> {
        self.tab_view.selected_page()
    }

    /// Bring a terminal to the front: window, tab and pane focus.
    pub fn reveal(&self, t: &TerminalWidget) {
        if let Some(page) = self.page_of(t) {
            self.tab_view.set_selected_page(&page);
        }
        self.win.present();
        split::focus_later(t);
    }

    // ── DEV panel ──────────────────────────────────────────────────────

    pub fn dev_panel(self: &Rc<Self>) -> Rc<crate::dev::DevPanel> {
        if let Some(p) = self.dev.borrow().as_ref() {
            return p.clone();
        }
        let p = crate::dev::DevPanel::build(self);
        self.dev_split.set_sidebar(Some(&p.root));
        *self.dev.borrow_mut() = Some(p.clone());
        p
    }

    pub fn set_dev_panel_visible(self: &Rc<Self>, visible: bool) {
        if visible {
            self.dev_panel();
        }
        self.dev_split.set_show_sidebar(visible);
        if self.dev_btn.is_active() != visible {
            self.dev_btn.set_active(visible);
        }
        if !visible && let Some(t) = self.current_terminal() {
            split::focus_later(&t);
        }
    }

    pub fn show_dev_page(self: &Rc<Self>, page: &str) {
        let p = self.dev_panel();
        p.show_page(page);
        self.set_dev_panel_visible(true);
    }

    /// Open a hint target: URLs / mail in the browser, folders in a new
    /// tab, files in `$EDITOR` in a split (or the default app without one).
    pub fn open_target(self: &Rc<Self>, target: &str) {
        let uri = if target.contains("://") {
            Some(target.to_string())
        } else if target.starts_with("www.") {
            Some(format!("https://{target}"))
        } else if target.contains('@') && !target.contains('/') {
            Some(format!("mailto:{target}"))
        } else {
            None
        };
        if let Some(uri) = uri {
            if let Err(e) = gio::AppInfo::launch_default_for_uri(&uri, None::<&gio::AppLaunchContext>) {
                self.toast(&e.to_string());
            }
            return;
        }
        let (path, suffix) = crate::terminal::split_line_suffix(target);
        let p = std::path::PathBuf::from(path);
        if p.is_dir() {
            self.new_tab(LaunchOptions { working_directory: Some(p), ..Default::default() });
            return;
        }
        if !p.exists() {
            self.toast(&format!("{}: {path}", tr("Not found")));
            return;
        }
        let editor = std::env::var("VISUAL").or_else(|_| std::env::var("EDITOR")).ok().filter(|e| !e.trim().is_empty());
        match editor {
            Some(ed) => {
                let mut cmd: Vec<String> = ed.split_whitespace().map(String::from).collect();
                if let Some(line) = suffix.split(':').nth(1).filter(|l| !l.is_empty()) {
                    cmd.push(format!("+{line}"));
                }
                cmd.push(path.to_string());
                let launch = LaunchOptions {
                    working_directory: p.parent().map(|d| d.to_path_buf()),
                    command: Some(cmd),
                    ..Default::default()
                };
                self.split_current(crate::keybinds::Dir::Right, launch);
            }
            None => {
                let uri = gio::File::for_path(&p).uri();
                if let Err(e) = gio::AppInfo::launch_default_for_uri(&uri, None::<&gio::AppLaunchContext>) {
                    self.toast(&e.to_string());
                }
            }
        }
    }

    pub fn split_current(self: &Rc<Self>, dir: crate::keybinds::Dir, launch: LaunchOptions) {
        match self.current_terminal() {
            Some(t) => {
                if let Some(new) = split::split(&t, dir, launch) {
                    self.wire_terminal(&new);
                }
            }
            None => self.new_tab(launch),
        }
    }

    /// Add a tab whose content was built elsewhere (workspaces).
    pub fn add_tab(self: &Rc<Self>, content: &gtk::Widget, terms: &[TerminalWidget], title: Option<&str>) {
        let root = split::new_root(content);
        let page = self.tab_view.append(&root);
        page.set_title(title.unwrap_or("GR3YB4RT"));
        for t in terms {
            self.wire_terminal(t);
        }
        self.tab_view.set_selected_page(&page);
        if let Some(t) = terms.first() {
            split::focus_later(t);
        }
    }

    /// The terminal whose title a tab shows.
    fn page_terminal(&self, root: &gtk::Box) -> Option<TerminalWidget> {
        let tracked = self
            .page_focus
            .borrow()
            .iter()
            .find(|(r, _)| r.upgrade().as_ref() == Some(root))
            .and_then(|(_, t)| t.upgrade())
            .filter(|t| split::root_of(t).as_ref() == Some(root));
        tracked.or_else(|| split::terminals_in(root).into_iter().next())
    }

    fn on_title(&self, t: &TerminalWidget) {
        if let Some(root) = split::root_of(t)
            && self.page_terminal(&root).as_ref() == Some(t)
        {
            self.tab_view.page(&root).set_title(&Self::display_title(t));
        }
        if self.last_focused.borrow().upgrade().as_ref() == Some(t) {
            self.update_title(t);
        }
    }

    fn update_title(&self, t: &TerminalWidget) {
        let title = Self::display_title(t);
        self.title.set_title(&title);
        self.title.set_subtitle(&t.cwd().map(|p| shorten_home(&p)).unwrap_or_default());
        self.win.set_title(Some(&format!("{title} — GR3YB4RT")));
        if let Some(page) = self.page_of(t) {
            page.set_title(&title);
        }
    }

    fn on_command_finished(&self, t: &TerminalWidget, code: i32, secs: u64) {
        let cfg = state().config.borrow().clone();
        if !cfg.notify_on_command_finish || secs < cfg.notify_after_secs {
            return;
        }
        if self.win.is_active() && self.current_terminal().as_ref() == Some(t) {
            return;
        }
        let Some(app) = self.win.application() else { return };
        let status = if code == 0 {
            tr("✔ finished").to_string()
        } else {
            trf("✘ exit code {}", &[&code])
        };
        let n = gio::Notification::new(&format!("GR3YB4RT: {status} ({secs}s)"));
        n.set_body(Some(&Self::display_title(t)));
        app.send_notification(Some("command-finished"), &n);
    }

    pub fn current_terminal(&self) -> Option<TerminalWidget> {
        if let Some(focus) = gtk::prelude::RootExt::focus(&self.win) {
            if let Some(t) = focus.downcast_ref::<TerminalWidget>() {
                return Some(t.clone());
            }
            // Focus in a search bar: use that pane's terminal.
            let mut cur = Some(focus);
            while let Some(w) = cur {
                if w.has_css_class(split::PANE_CLASS) {
                    return w
                        .downcast_ref::<gtk::Overlay>()
                        .and_then(|o| o.child())
                        .and_then(|c| c.downcast().ok());
                }
                cur = w.parent();
            }
        }
        let page = self.tab_view.selected_page()?;
        let terms = split::terminals_in(&page.child());
        let last = self.last_focused.borrow().upgrade();
        last.filter(|l| terms.contains(l)).or_else(|| terms.into_iter().next())
    }

    fn launch_for_new(&self) -> LaunchOptions {
        let inherit = state().config.borrow().inherit_working_directory;
        LaunchOptions {
            working_directory: inherit.then(|| self.current_terminal().and_then(|t| t.cwd())).flatten(),
            ..Default::default()
        }
    }

    pub fn new_tab(self: &Rc<Self>, launch: LaunchOptions) {
        let (pane, term) = split::new_pane(launch);
        let root = split::new_root(&pane);
        let page = self.tab_view.append(&root);
        page.set_title("GR3YB4RT");
        self.wire_terminal(&term);
        self.tab_view.set_selected_page(&page);
        split::focus_later(&term);
    }

    fn close_terminal(&self, t: &TerminalWidget) {
        if !split::close(t)
            && let Some(page) = self.page_of(t)
        {
            self.tab_view.close_page(&page);
        }
    }

    // ── Actions ────────────────────────────────────────────────────────

    pub fn dispatch(self: &Rc<Self>, action: &Action) {
        let term = self.current_terminal();
        let st = state();
        let with = |f: &dyn Fn(&TerminalWidget)| {
            if let Some(t) = &term {
                f(t);
            }
        };
        match action {
            Action::Copy => with(&|t| t.copy()),
            Action::Paste => with(&|t| t.paste()),
            Action::SelectAll => with(&|t| t.select_all()),
            Action::IncreaseFont(d) => with(&|t| t.change_font_size(*d)),
            Action::DecreaseFont(d) => with(&|t| t.change_font_size(-*d)),
            Action::ResetFont => with(&|t| t.reset_font_size()),
            Action::ScrollPageUp => with(&|t| t.scroll(Scroll::PageUp)),
            Action::ScrollPageDown => with(&|t| t.scroll(Scroll::PageDown)),
            Action::ScrollTop => with(&|t| t.scroll(Scroll::Top)),
            Action::ScrollBottom => with(&|t| t.scroll(Scroll::Bottom)),
            Action::JumpToPrompt(d) => with(&|t| t.jump_to_prompt(*d)),
            Action::Search => with(&|t| t.start_search()),
            Action::ToggleFullscreen => {
                if self.win.is_fullscreen() {
                    self.win.unfullscreen();
                } else {
                    self.win.fullscreen();
                }
            }
            Action::ToggleMaximize => {
                if self.win.is_maximized() {
                    self.win.unmaximize();
                } else {
                    self.win.maximize();
                }
            }
            Action::ToggleDecorations => {
                self.toolbar.set_reveal_top_bars(!self.toolbar.reveals_top_bars());
            }
            Action::ToggleQuickTerminal => {
                if let Some(app) = self.win.application().and_downcast::<adw::Application>() {
                    crate::quick::toggle(&app);
                }
            }
            Action::NewWindow => {
                if let Some(app) = self.win.application().and_downcast::<adw::Application>() {
                    Window::new(&app, self.launch_for_new(), false).win.present();
                }
            }
            Action::NewTab => self.new_tab(self.launch_for_new()),
            Action::CloseTab => {
                if let Some(p) = self.tab_view.selected_page() {
                    self.tab_view.close_page(&p);
                }
            }
            Action::NextTab => {
                if !self.tab_view.select_next_page() && self.tab_view.n_pages() > 0 {
                    self.tab_view.set_selected_page(&self.tab_view.nth_page(0));
                }
            }
            Action::PreviousTab => {
                let n = self.tab_view.n_pages();
                if !self.tab_view.select_previous_page() && n > 0 {
                    self.tab_view.set_selected_page(&self.tab_view.nth_page(n - 1));
                }
            }
            Action::GotoTab(n) => {
                let idx = *n as i32 - 1;
                if idx < self.tab_view.n_pages() {
                    self.tab_view.set_selected_page(&self.tab_view.nth_page(idx));
                }
            }
            Action::MoveTab(d) => {
                if let Some(p) = self.tab_view.selected_page() {
                    for _ in 0..d.unsigned_abs() {
                        if *d > 0 {
                            self.tab_view.reorder_forward(&p);
                        } else {
                            self.tab_view.reorder_backward(&p);
                        }
                    }
                }
            }
            Action::NewSplit(dir) => {
                if let Some(t) = term {
                    let launch = self.launch_for_new();
                    if let Some(new) = split::split(&t, *dir, launch) {
                        self.wire_terminal(&new);
                    }
                }
            }
            Action::CloseSurface => {
                if let Some(t) = term {
                    self.close_terminal(&t);
                }
            }
            Action::ToggleSplitZoom => with(&|t| split::toggle_zoom(t)),
            Action::EqualizeSplits => {
                if let Some(root) = term.as_ref().and_then(split::root_of) {
                    split::equalize(&root);
                }
            }
            Action::GotoSplit(dir) => with(&|t| split::goto(t, *dir)),
            Action::ResizeSplit(dir, n) => {
                with(&|t| split::resize(t, *dir, *n))
            }
            Action::ReloadConfig => reload_config(),
            Action::OpenConfig => {
                if let Some(path) = crate::config::config_path() {
                    let uri = gio::File::for_path(&path).uri();
                    if let Err(e) =
                        gio::AppInfo::launch_default_for_uri(&uri, None::<&gio::AppLaunchContext>)
                    {
                        self.toast(&trf("Could not open {}: {}", &[&path.display(), &e]));
                    }
                }
            }
            Action::ToggleTransparency => {
                st.toggle_transparency();
                self.toast(&trf("Opacity {}%", &[&format!("{:.0}", st.opacity.get() * 100.0)]));
            }
            Action::OpacityUp | Action::OpacityDown => {
                let step = if matches!(action, Action::OpacityUp) { 0.05 } else { -0.05 };
                st.set_opacity(st.opacity.get() + step);
                self.toast(&trf("Opacity {}%", &[&format!("{:.0}", st.opacity.get() * 100.0)]));
            }
            Action::ThemePicker => crate::theme_picker::show(&self.win),
            Action::NextTheme | Action::PreviousTheme => {
                let name = crate::theme_picker::cycle(matches!(action, Action::NextTheme));
                self.toast(&trf("Theme: {}", &[&name]));
            }
            Action::CommandPalette => crate::palette::show(self),
            Action::ControlCenter => {
                if self.toolbar.reveals_top_bars() {
                    self.cc_btn.popup();
                } else {
                    crate::palette::show(self);
                }
            }
            Action::OpenSettings => crate::settings::show(&self.win),
            Action::UndoCloseTab => {
                if !crate::session::reopen_closed(self) {
                    self.toast(tr("No closed tabs to reopen"));
                }
            }
            Action::CopyMode => with(&|t| t.toggle_copy_mode()),
            Action::Hints => with(&|t| t.start_hints()),
            Action::ToggleDevPanel => {
                let show = !self.dev_split.shows_sidebar();
                self.set_dev_panel_visible(show);
            }
            Action::OpenProfile => crate::palette::show_profiles(self),
            Action::OpenProject => crate::palette::show_projects(self),
            Action::AiCommand => {
                crate::dev::ai::ask::command_dialog(self);
            }
            Action::AiExplain => {
                self.show_dev_page("ai");
                let chat = self.dev_panel().chat.clone();
                chat.explain_last();
            }
            Action::About => {
                let dialog = adw::AboutDialog::builder()
                    .application_name("GR3YB4RT")
                    .application_icon(crate::APP_ID)
                    .developer_name("b4rt")
                    .version(env!("CARGO_PKG_VERSION"))
                    .comments(tr("Hacker terminal in Rust for Arch + Wayland + GNOME + NVIDIA"))
                    .license_type(gtk::License::MitX11)
                    .build();
                dialog.present(Some(&self.win));
            }
        }
    }

    /// Content of the open Control Center popover (debug snapshots).
    pub fn popover_content(&self) -> Option<gtk::Widget> {
        self.cc_btn.popover().and_then(|p| p.child())
    }

    /// Re-apply translated tooltips/labels (language change).
    pub fn refresh_chrome(&self) {
        let accel = |a: &Action| {
            state()
                .keybinds
                .borrow()
                .iter()
                .find(|(_, b)| b == a)
                .map(|(t, _)| gtk::accelerator_get_label(t.key, t.mods).to_string())
        };
        let with_accel = |label: &str, a: &Action| match accel(a) {
            Some(k) => format!("{label} ({k})"),
            None => label.to_string(),
        };
        self.new_tab_btn.set_tooltip_text(Some(&with_accel(tr("New tab"), &Action::NewTab)));
        self.pill.set_tooltip_text(Some(&with_accel(tr("Command palette"), &Action::CommandPalette)));
        self.cc_btn.set_tooltip_text(Some(&with_accel(tr("Control center"), &Action::ControlCenter)));
    }

    fn setup_actions(self: &Rc<Self>) {
        let simple: &[(&str, Action)] = &[
            ("new-tab", Action::NewTab),
            ("new-window", Action::NewWindow),
            ("split-right", Action::NewSplit(crate::keybinds::Dir::Right)),
            ("split-down", Action::NewSplit(crate::keybinds::Dir::Down)),
            ("theme-picker", Action::ThemePicker),
            ("toggle-transparency", Action::ToggleTransparency),
            ("search", Action::Search),
            ("open-config", Action::OpenConfig),
            ("reload-config", Action::ReloadConfig),
            ("copy", Action::Copy),
            ("paste", Action::Paste),
            ("about", Action::About),
            ("settings", Action::OpenSettings),
        ];
        for (name, action) in simple {
            let a = gio::SimpleAction::new(name, None);
            let weak = Rc::downgrade(self);
            let action = action.clone();
            a.connect_activate(move |_, _| {
                if let Some(w) = weak.upgrade() {
                    w.dispatch(&action);
                }
            });
            self.win.add_action(&a);
        }
    }

    /// (Re)build the capture-phase shortcut controller from the keybinds.
    pub fn install_shortcuts(self: &Rc<Self>) {
        if let Some(old) = self.shortcuts.take() {
            self.win.remove_controller(&old);
        }
        let controller = gtk::ShortcutController::new();
        controller.set_propagation_phase(gtk::PropagationPhase::Capture);
        controller.set_scope(gtk::ShortcutScope::Local);
        for (trigger, action) in state().keybinds.borrow().iter() {
            let weak = Rc::downgrade(self);
            let action = action.clone();
            let cb = gtk::CallbackAction::new(move |_, _| {
                if let Some(w) = weak.upgrade() {
                    let action = action.clone();
                    // Run after the event finishes (actions may destroy widgets).
                    glib::idle_add_local_once(move || w.dispatch(&action));
                }
                glib::Propagation::Stop
            });
            let trig = gtk::KeyvalTrigger::new(trigger.key, trigger.mods);
            controller.add_shortcut(gtk::Shortcut::new(Some(trig), Some(cb)));
        }
        self.win.add_controller(controller.clone());
        *self.shortcuts.borrow_mut() = Some(controller);
    }
}

pub fn reload_config() {
    let (cfg, err) = Config::load();
    let msg = match &err {
        Some(e) => trf("Config error: {}", &[e]),
        None => tr("Config reloaded").to_string(),
    };
    apply_config_all(cfg, Some(&msg));
}

/// Apply a config to every terminal and window; optionally toast a message.
pub fn apply_config_all(cfg: Config, msg: Option<&str>) {
    let errors = state().apply_config(cfg);
    refresh_logos();
    for w in all_windows() {
        w.install_shortcuts();
        w.refresh_chrome();
        if !errors.is_empty() {
            w.toast(&errors.join("; "));
        } else if let Some(m) = msg {
            w.toast(m);
        }
    }
}

/// Redraw the header logo in every window (theme / logo setting changed).
pub fn refresh_logos() {
    let tex = crate::logo::header_texture();
    for w in all_windows() {
        w.logo.set_paintable(tex.as_ref());
    }
    crate::logo::sync_system_icon();
}

pub fn refresh_all_chrome() {
    for w in all_windows() {
        w.refresh_chrome();
    }
}

/// The GR3YB4RT window that contains `widget`.
pub fn window_for(widget: &impl IsA<gtk::Widget>) -> Option<Rc<Window>> {
    let root = widget.root()?;
    all_windows().into_iter().find(|w| w.win.upcast_ref::<gtk::Root>() == &root)
}

fn shorten_home(p: &std::path::Path) -> String {
    if let Some(home) = dirs::home_dir()
        && let Ok(rest) = p.strip_prefix(&home)
    {
        return if rest.as_os_str().is_empty() {
            "~".into()
        } else {
            format!("~/{}", rest.display())
        };
    }
    p.display().to_string()
}
