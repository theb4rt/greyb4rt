//! `TerminalWidget`: a GTK4 widget that owns one PTY session and draws it.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ops::RangeInclusive;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::Duration;

use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Column, Direction, Line, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::term::search::{RegexIter, RegexSearch};
use alacritty_terminal::term::{ClipboardType, TermMode};
use alacritty_terminal::vte::ansi::Rgb as VteRgb;
use gtk::glib::subclass::Signal;
use gtk::prelude::*;
use gtk::subclass::prelude::*;
use gtk::{gdk, gio, glib};

use super::input::{self, Mods, MouseButton};
use super::links;
use super::pty::{ForegroundProcess, GridSize, PtyMsg, Session, SpawnOptions};
use super::render::{self, Fonts, RenderParams, RowCache};
use crate::state::state;

/// One labelled hint on screen.
pub struct HintItem {
    pub label: String,
    pub text: String,
    pub kind: super::hints::Kind,
    /// (viewport row, first col, last col) per covered row.
    pub segments: Vec<(usize, usize, usize)>,
}

#[derive(Default)]
pub struct HintState {
    pub items: Vec<HintItem>,
    pub typed: String,
}

#[derive(Default)]
pub struct SearchState {
    pub regex: Option<RegexSearch>,
    pub query: String,
    pub focused: Option<RangeInclusive<Point>>,
}

#[derive(Default, Clone)]
pub struct LaunchOptions {
    pub working_directory: Option<PathBuf>,
    pub command: Option<Vec<String>>,
    /// Extra environment for the child.
    pub env: Vec<(String, String)>,
    /// Variables removed from the inherited environment.
    pub env_unset: Vec<String>,
    /// Launch profile name (DEV panel), for pane identity.
    pub profile: Option<String>,
    /// Typed into the shell right after spawn, followed by Enter. Running
    /// commands this way keeps the user's PATH/aliases, history and a shell
    /// when the command exits.
    pub initial_input: Option<String>,
}

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct TerminalWidget {
        pub session: RefCell<Option<Session>>,
        pub launch: RefCell<LaunchOptions>,
        pub id: Cell<u64>,
        /// Profile/workspace command waiting for the first prompt.
        pub pending_input: RefCell<Option<String>>,
        /// Hardware keycodes currently held (kitty protocol repeat detection).
        pub held_keys: RefCell<std::collections::HashSet<u32>>,
        /// Copy mode (vi keys over the scrollback).
        pub copy_mode: Cell<bool>,
        pub copy_pending_g: Cell<bool>,
        pub hints: RefCell<Option<HintState>>,
        /// Scrollbar model: value = first visible line (0 = top of history).
        pub scroll_adj: gtk::Adjustment,
        pub scrollbar: RefCell<Option<gtk::Scrollbar>>,
        /// (history, display_offset, lines, alt screen) last pushed to the scrollbar.
        pub scroll_state: Cell<(usize, usize, usize, bool)>,
        pub scroll_syncing: Cell<bool>,
        pub scroll_flash: Cell<u64>,
        pub fonts: RefCell<Option<Fonts>>,
        pub font_size: Cell<f64>,
        pub cache: RefCell<RowCache>,
        pub grid: Cell<(usize, usize)>,
        pub pad: Cell<(f32, f32)>,
        pub title: RefCell<String>,
        pub exited: Cell<bool>,
        pub blink_on: Cell<bool>,
        pub blink_source: RefCell<Option<glib::SourceId>>,
        pub im: RefCell<Option<gtk::IMMulticontext>>,
        pub selecting: Cell<bool>,
        pub mouse_down: Cell<Option<MouseButton>>,
        pub last_cell: Cell<(usize, usize)>,
        pub scroll_accum: Cell<f64>,
        pub hover_link: RefCell<Option<(usize, usize, usize, String)>>,
        pub search: RefCell<SearchState>,
        pub search_ui: RefCell<Option<SearchUi>>,
        pub last_size: Cell<(i32, i32)>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for TerminalWidget {
        const NAME: &'static str = "GreybartTerminal";
        type Type = super::TerminalWidget;
        type ParentType = gtk::Widget;

        fn class_init(klass: &mut Self::Class) {
            klass.set_css_name("greybart-terminal");
            klass.set_accessible_role(gtk::AccessibleRole::Terminal);
        }
    }

    impl ObjectImpl for TerminalWidget {
        fn signals() -> &'static [Signal] {
            static SIGNALS: OnceLock<Vec<Signal>> = OnceLock::new();
            SIGNALS.get_or_init(|| {
                vec![
                    Signal::builder("title-changed").build(),
                    Signal::builder("cwd-changed").build(),
                    Signal::builder("child-exited").build(),
                    Signal::builder("bell").build(),
                    Signal::builder("notification").param_types([String::static_type()]).build(),
                    // Shift+label on a hint: open a URL / file (handled by the window).
                    Signal::builder("hint-open").param_types([String::static_type()]).build(),
                    Signal::builder("command-finished")
                        .param_types([i32::static_type(), u64::static_type()])
                        .build(),
                ]
            })
        }

        fn constructed(&self) {
            self.parent_constructed();
            let obj = self.obj();
            obj.set_focusable(true);
            obj.set_can_focus(true);
            obj.set_focus_on_click(true);
            obj.set_hexpand(true);
            obj.set_vexpand(true);
            obj.set_overflow(gtk::Overflow::Hidden);
            self.font_size.set(state().config.borrow().font_size);
            self.blink_on.set(true);
            obj.set_cursor_from_name(Some("text"));
            obj.setup_controllers();
            obj.setup_scrollbar_model();
            state().register(&obj);
        }

        fn dispose(&self) {
            if let Some(id) = self.blink_source.take() {
                id.remove();
            }
            // Dropping the session SIGHUPs the shell.
            self.session.take();
        }
    }

    impl WidgetImpl for TerminalWidget {
        fn realize(&self) {
            self.parent_realize();
            self.obj().rebuild_fonts();
        }

        fn measure(&self, orientation: gtk::Orientation, _for_size: i32) -> (i32, i32, i32, i32) {
            let fonts = self.fonts.borrow();
            let (cw, ch) = fonts.as_ref().map(|f| (f.cell_w, f.cell_h)).unwrap_or((8.0, 16.0));
            let cfg = state().config.borrow().clone();
            let (min, nat) = match orientation {
                gtk::Orientation::Horizontal => (
                    (cw * 10.0) as i32,
                    (cw * cfg.window_columns as f32) as i32 + 2 * cfg.padding_x as i32,
                ),
                _ => (
                    (ch * 3.0) as i32,
                    (ch * cfg.window_rows as f32) as i32 + 2 * cfg.padding_y as i32,
                ),
            };
            (min, nat, -1, -1)
        }

        fn size_allocate(&self, width: i32, height: i32, baseline: i32) {
            self.parent_size_allocate(width, height, baseline);
            self.last_size.set((width, height));
            self.obj().update_grid();
        }

        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            self.obj().draw(snapshot);
        }
    }
}

glib::wrapper! {
    pub struct TerminalWidget(ObjectSubclass<imp::TerminalWidget>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

/// Widgets of the per-pane search bar.
pub struct SearchUi {
    pub revealer: gtk::Revealer,
    pub entry: gtk::SearchEntry,
    pub count: gtk::Label,
}

impl TerminalWidget {
    pub fn new(launch: LaunchOptions) -> Self {
        static NEXT_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let obj: Self = glib::Object::new();
        *obj.imp().launch.borrow_mut() = launch;
        obj.imp().id.set(NEXT_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
        // Panes in background tabs never get a size: start their shell anyway
        // (agents and workspace commands must run) and resize when shown.
        let weak = obj.downgrade();
        glib::timeout_add_local_once(Duration::from_millis(250), move || {
            if let Some(t) = weak.upgrade() {
                t.ensure_spawned();
            }
        });
        obj
    }

    fn ensure_spawned(&self) {
        let imp = self.imp();
        if imp.session.borrow().is_some() || imp.exited.get() {
            return;
        }
        if imp.fonts.borrow().is_none() {
            let st = state();
            let family = st.config.borrow().font_family.clone();
            *imp.fonts.borrow_mut() = Some(self.make_fonts(&family));
        }
        let Some((cw, ch)) = imp.fonts.borrow().as_ref().map(|f| (f.cell_w, f.cell_h)) else { return };
        let cfg = state().config.borrow().clone();
        let size = GridSize { columns: cfg.window_columns.max(20) as usize, lines: cfg.window_rows.max(5) as usize };
        self.spawn(size, (cw as u16, ch as u16));
        imp.grid.set((size.columns, size.lines));
    }

    /// Type the pending command once zsh's line editor is reading (p10k's
    /// instant prompt prints a prompt earlier, while the tty still echoes).
    fn flush_pending_input(&self) {
        if self.imp().pending_input.borrow().is_none() {
            return;
        }
        let weak = self.downgrade();
        let mut tries = 0;
        glib::timeout_add_local(Duration::from_millis(40), move || {
            let Some(t) = weak.upgrade() else { return glib::ControlFlow::Break };
            tries += 1;
            let ready = t.imp().session.borrow().as_ref().is_none_or(|s| s.line_editor_active());
            if !ready && tries < 100 {
                return glib::ControlFlow::Continue;
            }
            if let Some(input) = t.imp().pending_input.borrow_mut().take() {
                t.write(format!("{}\r", input.trim()).into_bytes());
            }
            glib::ControlFlow::Break
        });
    }

    /// Stable id for this terminal (notifications, agent tracking).
    pub fn id(&self) -> u64 {
        self.imp().id.get()
    }

    pub fn profile(&self) -> Option<String> {
        self.imp().launch.borrow().profile.clone()
    }

    pub fn foreground_process(&self) -> Option<ForegroundProcess> {
        self.imp().session.borrow().as_ref()?.foreground_process()
    }

    /// `pty::now_ms()` of the last output (0 = none yet).
    pub fn last_output_ms(&self) -> u64 {
        self.imp()
            .session
            .borrow()
            .as_ref()
            .map(|s| s.shared.last_output.load(std::sync::atomic::Ordering::Relaxed))
            .unwrap_or(0)
    }

    /// Selected text, if any.
    pub fn selection_text(&self) -> Option<String> {
        self.with_term(|t| t.selection_to_string()).flatten().filter(|s| !s.trim().is_empty())
    }

    /// Text of the last finished command (prompt line + output) and its exit
    /// code, from the OSC 133 marks. Limited to the last `max_lines` lines.
    pub fn last_command_text(&self, max_lines: usize) -> Option<(String, Option<i32>)> {
        let session = self.imp().session.borrow();
        let s = session.as_ref()?;
        let (start, end, code) = s.shared.shell.lock().unwrap().last_command?;
        let term = s.shared.term.lock();
        let grid = term.grid();
        let hist = grid.history_size() as i64;
        let to_line = |abs: usize| Line((abs as i64 - hist) as i32);
        let top = term.topmost_line();
        let bottom = term.bottommost_line();
        let mut first = to_line(start).max(top);
        let last = to_line(end).min(bottom);
        if last < first {
            return None;
        }
        if (last.0 - first.0) as usize >= max_lines {
            first = Line(last.0 - max_lines as i32 + 1);
        }
        let cols = term.columns();
        let text = term.bounds_to_string(Point::new(first, Column(0)), Point::new(last, Column(cols - 1)));
        let text = text.lines().map(str::trim_end).collect::<Vec<_>>().join("\n");
        Some((text.trim().to_string(), code))
    }

    /// Visible screen text (fallback context when no OSC 133 marks exist).
    pub fn screen_text(&self, max_lines: usize) -> String {
        self.with_term(|t| {
            let last = Line(t.screen_lines() as i32 - 1);
            let first = Line((t.screen_lines() as i32 - max_lines as i32).max(0));
            let cols = t.columns();
            t.bounds_to_string(Point::new(first, Column(0)), Point::new(last, Column(cols - 1)))
        })
        .unwrap_or_default()
        .lines()
        .map(str::trim_end)
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_string()
    }

    /// Type text at the prompt WITHOUT pressing Enter (AI suggestions).
    pub fn insert_text(&self, text: &str) {
        let clean: String = text.chars().filter(|c| *c != '\n' && *c != '\r' && *c != '\x1b').collect();
        let bracketed =
            self.with_term(|t| t.mode().contains(TermMode::BRACKETED_PASTE)).unwrap_or(false);
        let data = if bracketed { format!("\x1b[200~{clean}\x1b[201~") } else { clean };
        self.scroll_to_bottom();
        self.write(data.into_bytes());
    }

    pub fn current_font_size(&self) -> f64 {
        self.imp().font_size.get()
    }

    pub fn title(&self) -> String {
        self.imp().title.borrow().clone()
    }

    pub fn cwd(&self) -> Option<PathBuf> {
        self.imp().session.borrow().as_ref().and_then(|s| s.cwd())
    }

    pub fn has_running_process(&self) -> bool {
        self.imp().session.borrow().as_ref().is_some_and(|s| s.has_foreground_process())
    }

    pub fn set_search_ui(&self, ui: SearchUi) {
        *self.imp().search_ui.borrow_mut() = Some(ui);
    }

    pub fn write(&self, bytes: impl Into<Vec<u8>>) {
        if let Some(s) = self.imp().session.borrow().as_ref() {
            s.write(bytes);
        }
    }

    fn with_term<R>(
        &self,
        f: impl FnOnce(&mut alacritty_terminal::term::Term<super::pty::Listener>) -> R,
    ) -> Option<R> {
        let session = self.imp().session.borrow();
        let s = session.as_ref()?;
        let mut term = s.shared.term.lock();
        Some(f(&mut term))
    }

    // ── Fonts & geometry ────────────────────────────────────────────────

    fn make_fonts(&self, family: &str) -> Fonts {
        use std::hash::{Hash, Hasher};
        let imp = self.imp();
        let st = state();
        let features = st.config.borrow().font_features.trim().to_string();
        let mut h = std::collections::hash_map::DefaultHasher::new();
        features.hash(&mut h);
        let mut f = Fonts::new(
            self.pango_context(),
            family,
            imp.font_size.get(),
            (st.font_generation.get() * 1000 + (imp.font_size.get() * 10.0) as u64) ^ (h.finish() << 20),
        );
        f.features = features;
        f
    }

    fn rebuild_fonts(&self) {
        let imp = self.imp();
        let st = state();
        let family = st.config.borrow().font_family.clone();
        let fonts = self.make_fonts(&family);
        *imp.fonts.borrow_mut() = Some(fonts);
        imp.cache.borrow_mut().clear();
        self.update_grid();
        self.queue_resize();
        self.queue_draw();
    }

    fn update_grid(&self) {
        let imp = self.imp();
        let (width, height) = imp.last_size.get();
        if width <= 0 || height <= 0 {
            return;
        }
        let Some((cw, ch)) = imp.fonts.borrow().as_ref().map(|f| (f.cell_w, f.cell_h)) else {
            return;
        };
        let cfg = state().config.borrow().clone();
        let (px, py) = (cfg.padding_x as f32, cfg.padding_y as f32);
        let cols = (((width as f32 - 2.0 * px) / cw).floor() as usize).max(2);
        let lines = (((height as f32 - 2.0 * py) / ch).floor() as usize).max(1);
        // Balance leftover space around the grid (window-padding-balance).
        let extra_x = ((width as f32 - 2.0 * px - cols as f32 * cw) / 2.0).max(0.0).floor();
        let extra_y = ((height as f32 - 2.0 * py - lines as f32 * ch) / 2.0).max(0.0).floor();
        imp.pad.set((px + extra_x, py + extra_y));

        let size = GridSize { columns: cols, lines };
        let cell = (cw as u16, ch as u16);
        if imp.session.borrow().is_none() && !imp.exited.get() {
            self.spawn(size, cell);
        } else if imp.grid.get() != (cols, lines)
            && let Some(s) = imp.session.borrow_mut().as_mut()
        {
            s.resize(size, cell);
        }
        imp.grid.set((cols, lines));
        self.update_search_matches();
    }

    fn spawn(&self, size: GridSize, cell: (u16, u16)) {
        let imp = self.imp();
        let cfg = state().config.borrow().clone();
        let launch = imp.launch.borrow().clone();
        let shell = cfg
            .shell
            .clone()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| std::env::var("SHELL").ok())
            .unwrap_or_else(|| "/bin/sh".into());
        let mut env: HashMap<String, String> = launch.env.iter().cloned().collect();
        let (program, args) = match launch.command {
            Some(cmd) if !cmd.is_empty() => (cmd[0].clone(), cmd[1..].to_vec()),
            _ => {
                if cfg.shell_integration {
                    crate::shell_integration::inject(&shell, &mut env);
                }
                (shell, Vec::new())
            }
        };
        // alacritty can only add variables: remove them with `env -u`.
        let (program, args) = if launch.env_unset.is_empty() {
            (program, args)
        } else {
            let mut a = Vec::new();
            for v in &launch.env_unset {
                a.push("-u".to_string());
                a.push(v.clone());
            }
            a.push(program);
            a.extend(args);
            ("env".to_string(), a)
        };
        let working_directory = launch
            .working_directory
            .filter(|p| p.is_dir())
            .or_else(dirs::home_dir);
        let opts = SpawnOptions {
            shell: program,
            args,
            working_directory,
            env,
            scrollback: cfg.scrollback_lines,
        };
        match Session::spawn(opts, size, cell) {
            Ok(session) => {
                let rx = session.rx.clone();
                *imp.session.borrow_mut() = Some(session);
                if let Some(input) = launch.initial_input.filter(|s| !s.trim().is_empty()) {
                    // Typed at the first prompt (OSC 133;A from shell
                    // integration) so it isn't echoed before zsh is ready.
                    // Without integration, fall back to a short delay.
                    *imp.pending_input.borrow_mut() = Some(input);
                    let weak = self.downgrade();
                    let wait = if cfg.shell_integration { 4000 } else { 700 };
                    glib::timeout_add_local_once(Duration::from_millis(wait), move || {
                        if let Some(t) = weak.upgrade() {
                            t.flush_pending_input();
                        }
                    });
                }
                let weak = self.downgrade();
                glib::spawn_future_local(async move {
                    while let Ok(msg) = rx.recv().await {
                        let Some(t) = weak.upgrade() else { break };
                        t.handle_msg(msg);
                    }
                });
                self.restart_blink();
            }
            Err(e) => {
                log::error!("spawn failed: {e:#}");
                *imp.title.borrow_mut() = format!("error: {e}");
                self.emit_by_name::<()>("title-changed", &[]);
            }
        }
    }

    fn handle_msg(&self, msg: PtyMsg) {
        let imp = self.imp();
        match msg {
            PtyMsg::Wakeup => {
                if let Some(s) = imp.session.borrow().as_ref() {
                    s.shared.wake_pending.store(false, std::sync::atomic::Ordering::Release);
                }
                if imp.search.borrow().regex.is_some() {
                    self.update_search_matches();
                }
                self.queue_draw();
            }
            PtyMsg::Title(t) => {
                *imp.title.borrow_mut() = t;
                self.emit_by_name::<()>("title-changed", &[]);
            }
            PtyMsg::ResetTitle => {
                imp.title.borrow_mut().clear();
                self.emit_by_name::<()>("title-changed", &[]);
            }
            PtyMsg::Bell => self.emit_by_name::<()>("bell", &[]),
            PtyMsg::ClipboardStore(ty, text) => {
                let cb = match ty {
                    ClipboardType::Clipboard => self.clipboard(),
                    ClipboardType::Selection => self.primary_clipboard(),
                };
                cb.set_text(&text);
            }
            PtyMsg::ClipboardLoad(ty, fmt) => {
                let cb = match ty {
                    ClipboardType::Clipboard => self.clipboard(),
                    ClipboardType::Selection => self.primary_clipboard(),
                };
                let weak = self.downgrade();
                glib::spawn_future_local(async move {
                    let text = cb.read_text_future().await.ok().flatten().unwrap_or_default();
                    if let Some(t) = weak.upgrade() {
                        t.write(fmt(&text).into_bytes());
                    }
                });
            }
            PtyMsg::ColorRequest(index, fmt) => {
                let theme = state().theme.borrow().clone();
                let colors = self.with_term(|t| t.colors()[index]).flatten();
                let rgb = colors.map(|c| crate::theme::Rgb::new(c.r, c.g, c.b)).unwrap_or(
                    match index {
                        0..=255 => theme.indexed(index as u8),
                        257 => theme.background,
                        258 => theme.cursor,
                        _ => theme.foreground,
                    },
                );
                self.write(fmt(VteRgb { r: rgb.r, g: rgb.g, b: rgb.b }).into_bytes());
            }
            PtyMsg::TextAreaSizeRequest(fmt) => {
                let (cols, lines) = imp.grid.get();
                let (cw, ch) =
                    imp.fonts.borrow().as_ref().map(|f| (f.cell_w, f.cell_h)).unwrap_or((8.0, 16.0));
                let ws = alacritty_terminal::event::WindowSize {
                    num_lines: lines as u16,
                    num_cols: cols as u16,
                    cell_width: cw as u16,
                    cell_height: ch as u16,
                };
                self.write(fmt(ws).into_bytes());
            }
            PtyMsg::CwdChanged => self.emit_by_name::<()>("cwd-changed", &[]),
            PtyMsg::Notify(text) => self.emit_by_name::<()>("notification", &[&text]),
            PtyMsg::PromptReady => self.flush_pending_input(),
            PtyMsg::CommandStarted => {}
            PtyMsg::CommandFinished(code) => {
                let started = imp.session.borrow().as_ref().and_then(|s| {
                    s.shared.shell.lock().unwrap().command_started.take()
                });
                if let Some(start) = started {
                    let secs = start.elapsed().as_secs();
                    self.emit_by_name::<()>("command-finished", &[&code.unwrap_or(0), &secs]);
                }
            }
            PtyMsg::Exited => {
                if !imp.exited.replace(true) {
                    self.emit_by_name::<()>("child-exited", &[]);
                }
            }
        }
    }

    // ── Drawing ────────────────────────────────────────────────────────

    fn draw(&self, snapshot: &gtk::Snapshot) {
        self.check_scrollbar();
        let imp = self.imp();
        let st = state();
        let theme = st.theme.borrow();
        let cfg = st.config.borrow();
        let fonts_ref = imp.fonts.borrow();
        let Some(fonts) = fonts_ref.as_ref() else { return };
        let session = imp.session.borrow();
        let width = self.width() as f32;
        let height = self.height() as f32;
        let focused = self.has_focus();
        let in_split = self.ancestor(gtk::Paned::static_type()).is_some();

        let Some(s) = session.as_ref() else {
            snapshot.append_color(
                &theme.background.to_rgba(st.opacity.get() as f32),
                &gtk::graphene::Rect::new(0.0, 0.0, width, height),
            );
            return;
        };
        let term = s.shared.term.lock();
        let search = imp.search.borrow();
        let matches = self.visible_matches(&term, &search);
        let hover = imp.hover_link.borrow().as_ref().map(|h| (h.0, h.1, h.2));
        let (pad_x, pad_y) = imp.pad.get();
        let params = RenderParams {
            theme: &theme,
            fonts,
            opacity: st.opacity.get() as f32,
            focused,
            cursor_blink_on: imp.blink_on.get() || !cfg.cursor_blink,
            cursor_style: cfg.cursor_style,
            pad_x,
            pad_y,
            bold_is_bright: cfg.bold_is_bright,
            search_matches: &matches,
            focused_match: search.focused.as_ref(),
            hover_link: hover,
            unfocused_fill: (in_split && !focused)
                .then(|| (1.0 - cfg.unfocused_split_opacity) as f32),
        };
        render::render(snapshot, width, height, &term, &params, &mut imp.cache.borrow_mut());
        let images = super::graphics::visible(&mut s.shared.graphics.lock().unwrap(), &term);
        drop(term);
        if !images.is_empty() {
            use gtk::graphene::Rect;
            snapshot.push_clip(&Rect::new(0.0, 0.0, width, height));
            for img in images {
                let x = pad_x + img.col as f32 * fonts.cell_w + img.offset.0;
                let y = pad_y + img.row as f32 * fonts.cell_h + img.offset.1;
                let (sx, sy, sw, sh) = img.src;
                let (kx, ky) = (img.size.0 / sw, img.size.1 / sh);
                snapshot.push_clip(&Rect::new(x, y, img.size.0, img.size.1));
                let full = Rect::new(x - sx * kx, y - sy * ky, img.tex_size.0 * kx, img.tex_size.1 * ky);
                snapshot.append_scaled_texture(&img.texture, gtk::gsk::ScalingFilter::Linear, &full);
                snapshot.pop();
            }
            snapshot.pop();
        }
        self.draw_modes(snapshot, fonts, &theme, width);
    }

    /// Copy-mode badge and hint labels, drawn over the grid.
    fn draw_modes(&self, snapshot: &gtk::Snapshot, fonts: &Fonts, theme: &crate::theme::Theme, width: f32) {
        use gtk::graphene::{Point as GPoint, Rect};
        use gtk::gsk::RoundedRect;
        let imp = self.imp();
        let (pad_x, pad_y) = imp.pad.get();
        let (cw, ch) = (fonts.cell_w, fonts.cell_h);
        let accent = theme.accent;
        let pill = |snapshot: &gtk::Snapshot, text: &str, x: f32, y: f32, bg: gtk::gdk::RGBA, fg: gtk::gdk::RGBA, typed: usize| {
            let layout = self.create_pango_layout(Some(text));
            let mut desc = fonts.regular.clone();
            desc.set_weight(gtk::pango::Weight::Bold);
            layout.set_font_description(Some(&desc));
            if typed > 0 {
                let attrs = gtk::pango::AttrList::new();
                let mut a = gtk::pango::AttrInt::new_foreground_alpha(26000);
                a.set_start_index(0);
                a.set_end_index(typed as u32);
                attrs.insert(a);
                layout.set_attributes(Some(&attrs));
            }
            let (_, logical) = layout.pixel_extents();
            let (w, h) = (logical.width() as f32 + 8.0, ch.max(logical.height() as f32));
            let r = Rect::new(x, y, w, h);
            snapshot.push_rounded_clip(&RoundedRect::from_rect(r, 4.0));
            snapshot.append_color(&bg, &r);
            snapshot.pop();
            snapshot.save();
            snapshot.translate(&GPoint::new(x + 4.0, y + (h - logical.height() as f32) / 2.0));
            snapshot.append_layout(&layout, &fg);
            snapshot.restore();
            w
        };

        if imp.copy_mode.get() {
            let label = if self.with_term(|t| t.selection.is_some()).unwrap_or(false) {
                crate::i18n::tr("VISUAL")
            } else {
                crate::i18n::tr("COPY")
            };
            let est = label.chars().count() as f32 * cw + 8.0;
            pill(snapshot, label, width - est - 14.0, 6.0, accent.to_rgba(0.95), theme.background.to_rgba(1.0), 0);
        }

        if let Some(h) = imp.hints.borrow().as_ref() {
            snapshot.append_color(&theme.background.to_rgba(0.35), &Rect::new(0.0, 0.0, width, self.height() as f32));
            for item in h.items.iter().filter(|i| i.label.starts_with(&h.typed)) {
                for &(row, c0, c1) in &item.segments {
                    let x = pad_x + c0 as f32 * cw;
                    let y = pad_y + (row + 1) as f32 * ch - 2.0;
                    snapshot.append_color(&accent.to_rgba(0.9), &Rect::new(x, y, (c1 + 1 - c0) as f32 * cw, 2.0));
                }
                if let Some(&(row, c0, _)) = item.segments.first() {
                    let x = (pad_x + c0 as f32 * cw - 2.0).max(0.0);
                    let y = pad_y + row as f32 * ch;
                    pill(
                        snapshot,
                        &item.label,
                        x,
                        y,
                        theme.palette[3].to_rgba(1.0),
                        theme.background.to_rgba(1.0),
                        h.typed.len(),
                    );
                }
            }
        }
    }

    fn visible_matches(
        &self,
        term: &alacritty_terminal::term::Term<super::pty::Listener>,
        search: &SearchState,
    ) -> Vec<RangeInclusive<Point>> {
        // RegexIter needs &mut RegexSearch; clone the DFA-backed search cheaply per frame.
        let Some(regex) = search.regex.as_ref() else { return Vec::new() };
        let mut regex = regex.clone();
        let off = term.grid().display_offset() as i32;
        let start = Point::new(Line(-off), Column(0));
        let end = Point::new(Line(term.screen_lines() as i32 - 1 - off), term.last_column());
        RegexIter::new(start, end, Direction::Right, term, &mut regex).take(500).collect()
    }

    /// Re-read style-related state (theme/opacity).
    pub fn refresh_style(&self, clear_cache: bool) {
        if clear_cache {
            self.imp().cache.borrow_mut().clear();
        }
        self.queue_draw();
    }

    pub fn reload_config(&self) {
        self.imp().font_size.set(state().config.borrow().font_size);
        self.rebuild_fonts();
        self.restart_blink();
    }

    // ── Cursor blink ───────────────────────────────────────────────────

    fn restart_blink(&self) {
        let imp = self.imp();
        if let Some(id) = imp.blink_source.take() {
            id.remove();
        }
        imp.blink_on.set(true);
        if !state().config.borrow().cursor_blink {
            return;
        }
        let weak = self.downgrade();
        let id = glib::timeout_add_local(Duration::from_millis(600), move || {
            let Some(t) = weak.upgrade() else { return glib::ControlFlow::Break };
            if t.has_focus() {
                let imp = t.imp();
                imp.blink_on.set(!imp.blink_on.get());
                t.queue_draw();
            }
            glib::ControlFlow::Continue
        });
        *imp.blink_source.borrow_mut() = Some(id);
    }

    // ── Actions ────────────────────────────────────────────────────────

    pub fn copy(&self) {
        if let Some(Some(text)) = self.with_term(|t| t.selection_to_string())
            && !text.is_empty()
        {
            self.clipboard().set_text(&text);
        }
    }

    pub fn paste(&self) {
        self.paste_from(self.clipboard());
    }

    fn paste_from(&self, cb: gdk::Clipboard) {
        let weak = self.downgrade();
        glib::spawn_future_local(async move {
            let Ok(Some(text)) = cb.read_text_future().await else { return };
            if let Some(t) = weak.upgrade() {
                t.paste_text(&text);
            }
        });
    }

    pub fn paste_text(&self, text: &str) {
        let bracketed =
            self.with_term(|t| t.mode().contains(TermMode::BRACKETED_PASTE)).unwrap_or(false);
        let data = if bracketed {
            let clean = text.replace("\x1b[201~", "");
            format!("\x1b[200~{clean}\x1b[201~")
        } else {
            text.replace("\r\n", "\r").replace('\n', "\r")
        };
        self.scroll_to_bottom();
        self.write(data.into_bytes());
    }

    pub fn select_all(&self) {
        self.with_term(|t| {
            let start = Point::new(t.topmost_line(), Column(0));
            let end = Point::new(t.bottommost_line(), t.last_column());
            let mut sel = Selection::new(SelectionType::Simple, start, Side::Left);
            sel.update(end, Side::Right);
            t.selection = Some(sel);
        });
        self.queue_draw();
    }

    pub fn scroll(&self, scroll: Scroll) {
        self.with_term(|t| t.scroll_display(scroll));
        self.update_search_matches();
        self.queue_draw();
    }

    pub fn scroll_to_bottom(&self) {
        let scrolled = self.with_term(|t| t.grid().display_offset() != 0).unwrap_or(false);
        if scrolled {
            self.scroll(Scroll::Bottom);
        }
    }

    pub fn change_font_size(&self, delta: f64) {
        let imp = self.imp();
        imp.font_size.set((imp.font_size.get() + delta).clamp(4.0, 96.0));
        self.rebuild_fonts();
    }

    pub fn reset_font_size(&self) {
        self.imp().font_size.set(state().config.borrow().font_size);
        self.rebuild_fonts();
    }

    pub fn jump_to_prompt(&self, delta: i32) {
        let session = self.imp().session.borrow();
        let Some(s) = session.as_ref() else { return };
        let prompts = s.shared.shell.lock().unwrap().prompts.clone();
        if prompts.is_empty() {
            return;
        }
        let mut term = s.shared.term.lock();
        let history = term.grid().history_size();
        let offset = term.grid().display_offset();
        let top = history - offset; // absolute line at viewport top
        let target = if delta < 0 {
            prompts.iter().rev().find(|&&p| p < top).copied()
        } else {
            prompts.iter().find(|&&p| p > top).copied()
        };
        let target = match target {
            Some(t) => t,
            None if delta > 0 => history, // past last prompt: back to bottom
            None => return,
        };
        let new_offset = history.saturating_sub(target).min(history) as i32;
        term.scroll_display(Scroll::Delta(new_offset - offset as i32));
        drop(term);
        drop(session);
        self.queue_draw();
    }

    // ── Search ─────────────────────────────────────────────────────────

    pub fn start_search(&self) {
        let ui = self.imp().search_ui.borrow();
        if let Some(ui) = ui.as_ref() {
            ui.revealer.set_reveal_child(true);
            ui.entry.grab_focus();
            ui.entry.select_region(0, -1);
        }
    }

    pub fn end_search(&self) {
        let imp = self.imp();
        *imp.search.borrow_mut() = SearchState::default();
        if let Some(ui) = imp.search_ui.borrow().as_ref() {
            ui.revealer.set_reveal_child(false);
            ui.count.set_text("");
        }
        self.grab_focus();
        self.queue_draw();
    }

    pub fn set_search_query(&self, query: &str) {
        let imp = self.imp();
        {
            let mut s = imp.search.borrow_mut();
            s.query = query.to_string();
            s.focused = None;
            s.regex = if query.is_empty() {
                None
            } else {
                // Literal search; smart-case handled by alacritty (lowercase = insensitive).
                RegexSearch::new(&regex_escape(query)).ok()
            };
        }
        self.search_next(false);
    }

    pub fn search_next(&self, backwards: bool) {
        let imp = self.imp();
        let found = {
            let mut search = imp.search.borrow_mut();
            let focused = search.focused.clone();
            let Some(regex) = search.regex.as_mut() else {
                drop(search);
                self.update_search_matches();
                self.queue_draw();
                return;
            };
            self.with_term(|t| {
                let origin = match (&focused, backwards) {
                    (Some(m), false) => *m.end(),
                    (Some(m), true) => *m.start(),
                    (None, _) => {
                        let off = t.grid().display_offset() as i32;
                        if backwards {
                            Point::new(Line(t.screen_lines() as i32 - 1 - off), t.last_column())
                        } else {
                            Point::new(Line(-off), Column(0))
                        }
                    }
                };
                let dir = if backwards { Direction::Left } else { Direction::Right };
                let side = if backwards { Side::Left } else { Side::Right };
                let m = t.search_next(regex, origin, dir, side, None);
                if let Some(m) = &m {
                    t.scroll_to_point(*m.start());
                }
                m
            })
            .flatten()
        };
        imp.search.borrow_mut().focused = found;
        self.update_search_matches();
        self.queue_draw();
    }

    fn update_search_matches(&self) {
        let imp = self.imp();
        let Some(ui) = imp.search_ui.borrow().as_ref().map(|u| u.count.clone()) else { return };
        let search = imp.search.borrow();
        if search.regex.is_none() {
            ui.set_text("");
            return;
        }
        let n = imp
            .session
            .borrow()
            .as_ref()
            .map(|s| self.visible_matches(&s.shared.term.lock(), &search).len())
            .unwrap_or(0);
        ui.set_text(&if n == 0 {
            crate::i18n::tr("no matches").to_string()
        } else {
            crate::i18n::trf("{} visible", &[&n])
        });
    }

    // ── Input ──────────────────────────────────────────────────────────

    // ── Copy mode ──────────────────────────────────────────────────────

    pub fn in_copy_mode(&self) -> bool {
        self.imp().copy_mode.get()
    }

    pub fn toggle_copy_mode(&self) {
        self.cancel_hints();
        let imp = self.imp();
        let on = !imp.copy_mode.get();
        imp.copy_mode.set(on);
        imp.copy_pending_g.set(false);
        self.with_term(|t| {
            if t.mode().contains(TermMode::VI) != on {
                t.toggle_vi_mode();
            }
            if !on {
                t.selection = None;
            }
        });
        if !on {
            self.scroll(Scroll::Bottom);
        }
        self.grab_focus();
        self.queue_draw();
    }

    /// Vim-style keys in copy mode. Always consumes the key.
    fn on_copy_key(&self, key: gdk::Key, mods: gdk::ModifierType) {
        use alacritty_terminal::vi_mode::ViMotion as M;
        use gdk::Key as K;
        let imp = self.imp();
        let ctrl = mods.contains(gdk::ModifierType::CONTROL_MASK);
        let pending_g = imp.copy_pending_g.replace(false);

        enum Do {
            Motion(M, usize),
            Top,
            Bottom,
            Select(SelectionType),
            Yank,
            Exit,
            Search,
            Next(bool),
            None,
        }
        let half = self.imp().grid.get().1.max(2) / 2;
        let page = self.imp().grid.get().1.max(2) - 1;
        let act = match (ctrl, key) {
            (true, K::u) => Do::Motion(M::Up, half),
            (true, K::d) => Do::Motion(M::Down, half),
            (true, K::b) => Do::Motion(M::Up, page),
            (true, K::f) => Do::Motion(M::Down, page),
            (true, K::v) => Do::Select(SelectionType::Block),
            (true, K::c) => Do::Exit,
            (_, K::Escape) => {
                if self.with_term(|t| t.selection.take().is_some()).unwrap_or(false) {
                    Do::None
                } else {
                    Do::Exit
                }
            }
            (false, K::q) => Do::Exit,
            (false, K::h | K::Left) => Do::Motion(M::Left, 1),
            (false, K::j | K::Down) => Do::Motion(M::Down, 1),
            (false, K::k | K::Up) => Do::Motion(M::Up, 1),
            (false, K::l | K::Right) => Do::Motion(M::Right, 1),
            (false, K::w) => Do::Motion(M::SemanticRight, 1),
            (false, K::b) => Do::Motion(M::SemanticLeft, 1),
            (false, K::e) => Do::Motion(M::SemanticRightEnd, 1),
            (false, K::W) => Do::Motion(M::WordRight, 1),
            (false, K::B) => Do::Motion(M::WordLeft, 1),
            (false, K::E) => Do::Motion(M::WordRightEnd, 1),
            (false, K::_0 | K::Home) => Do::Motion(M::First, 1),
            (false, K::asciicircum) => Do::Motion(M::FirstOccupied, 1),
            (false, K::dollar | K::End) => Do::Motion(M::Last, 1),
            (false, K::H) => Do::Motion(M::High, 1),
            (false, K::M) => Do::Motion(M::Middle, 1),
            (false, K::L) => Do::Motion(M::Low, 1),
            (false, K::percent) => Do::Motion(M::Bracket, 1),
            (false, K::braceleft) => Do::Motion(M::ParagraphUp, 1),
            (false, K::braceright) => Do::Motion(M::ParagraphDown, 1),
            (false, K::Page_Up) => Do::Motion(M::Up, page),
            (false, K::Page_Down) => Do::Motion(M::Down, page),
            (false, K::g) if pending_g => Do::Top,
            (false, K::g) => {
                imp.copy_pending_g.set(true);
                Do::None
            }
            (false, K::G) => Do::Bottom,
            (false, K::v) => Do::Select(SelectionType::Simple),
            (false, K::V) => Do::Select(SelectionType::Lines),
            (false, K::y | K::Return | K::KP_Enter) => Do::Yank,
            (false, K::slash | K::question) => Do::Search,
            (false, K::n) => Do::Next(false),
            (false, K::N) => Do::Next(true),
            _ => Do::None,
        };
        match act {
            Do::Motion(m, n) => {
                self.with_term(|t| {
                    for _ in 0..n {
                        t.vi_motion(m);
                    }
                    let p = t.vi_mode_cursor.point;
                    t.scroll_to_point(p);
                });
            }
            Do::Top => {
                self.with_term(|t| t.vi_goto_point(Point::new(t.topmost_line(), Column(0))));
            }
            Do::Bottom => {
                self.with_term(|t| t.vi_goto_point(Point::new(t.bottommost_line(), Column(0))));
            }
            Do::Select(ty) => {
                self.with_term(|t| {
                    let p = t.vi_mode_cursor.point;
                    if t.selection.as_ref().is_some_and(|s| s.ty == ty) {
                        t.selection = None;
                    } else {
                        let mut s = Selection::new(ty, p, Side::Left);
                        s.update(p, Side::Right);
                        t.selection = Some(s);
                    }
                });
            }
            Do::Yank => {
                let text = self.with_term(|t| {
                    t.selection_to_string().filter(|s| !s.is_empty()).unwrap_or_else(|| {
                        let line = t.vi_mode_cursor.point.line;
                        t.bounds_to_string(Point::new(line, Column(0)), Point::new(line, t.last_column()))
                            .trim_end()
                            .to_string()
                    })
                });
                if let Some(text) = text.filter(|s| !s.is_empty()) {
                    self.clipboard().set_text(&text);
                }
                self.toggle_copy_mode();
                return;
            }
            Do::Exit => {
                self.toggle_copy_mode();
                return;
            }
            Do::Search => self.start_search(),
            Do::Next(back) => {
                self.search_next(back);
                let m = imp.search.borrow().focused.clone();
                if let Some(m) = m {
                    self.with_term(|t| t.vi_goto_point(*m.start()));
                }
            }
            Do::None => {}
        }
        self.queue_draw();
    }

    // ── Hints ──────────────────────────────────────────────────────────

    /// Debug aid: feed a key to copy mode / hints as if typed.
    pub fn debug_key(&self, key: gdk::Key, mods: gdk::ModifierType) {
        if self.imp().hints.borrow().is_some() {
            self.on_hint_key(key, mods);
        } else if self.imp().copy_mode.get() {
            self.on_copy_key(key, mods);
        }
    }

    pub fn cancel_hints(&self) {
        if self.imp().hints.take().is_some() {
            self.queue_draw();
        }
    }

    /// Visible text as logical lines (wrapped rows joined), with the
    /// (byte offset, viewport row, column) of every character.
    fn visible_logical_lines(&self) -> Vec<(String, Vec<(usize, usize, usize)>)> {
        use alacritty_terminal::term::cell::Flags;
        self.with_term(|t| {
            let off = t.grid().display_offset() as i32;
            let (lines, cols) = (t.screen_lines(), t.columns());
            let mut out = Vec::new();
            let (mut text, mut map) = (String::new(), Vec::new());
            for row in 0..lines {
                let r = &t.grid()[Line(row as i32 - off)];
                for col in 0..cols {
                    let cell = &r[Column(col)];
                    if cell.flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) {
                        continue;
                    }
                    map.push((text.len(), row, col));
                    text.push(cell.c);
                }
                if !r[Column(cols - 1)].flags.contains(Flags::WRAPLINE) {
                    out.push((std::mem::take(&mut text), std::mem::take(&mut map)));
                }
            }
            if !text.is_empty() {
                out.push((text, map));
            }
            out
        })
        .unwrap_or_default()
    }

    pub fn start_hints(&self) {
        use super::hints;
        if self.imp().hints.borrow().is_some() {
            self.cancel_hints();
            return;
        }
        let mut items = Vec::new();
        for (text, map) in self.visible_logical_lines() {
            for f in hints::find(&text) {
                let mut segments: Vec<(usize, usize, usize)> = Vec::new();
                for &(_, row, col) in map.iter().filter(|m| m.0 >= f.start && m.0 < f.end) {
                    match segments.last_mut() {
                        Some(s) if s.0 == row => s.2 = col,
                        _ => segments.push((row, col, col)),
                    }
                }
                items.push(HintItem {
                    label: String::new(),
                    text: text[f.start..f.end].to_string(),
                    kind: f.kind,
                    segments,
                });
            }
        }
        if items.is_empty() {
            return;
        }
        // Labels: bottom of the screen (most recent output) gets the shortest.
        items.reverse();
        let labels = hints::labels(items.len());
        for (item, label) in items.iter_mut().zip(labels) {
            item.label = label;
        }
        *self.imp().hints.borrow_mut() = Some(HintState { items, typed: String::new() });
        self.grab_focus();
        self.queue_draw();
    }

    /// Typing a label: copy; Shift+label: open; Alt+label: paste at prompt.
    fn on_hint_key(&self, key: gdk::Key, mods: gdk::ModifierType) {
        let imp = self.imp();
        if key == gdk::Key::Escape {
            self.cancel_hints();
            return;
        }
        let chosen = {
            let mut hints = imp.hints.borrow_mut();
            let Some(h) = hints.as_mut() else { return };
            if key == gdk::Key::BackSpace {
                h.typed.pop();
                None
            } else if let Some(c) = key.to_unicode().filter(|c| c.is_ascii_alphabetic()) {
                h.typed.push(c.to_ascii_lowercase());
                let matching: Vec<&HintItem> = h.items.iter().filter(|i| i.label.starts_with(&h.typed)).collect();
                match matching.as_slice() {
                    [] => {
                        h.typed.pop();
                        None
                    }
                    [one] if one.label == h.typed => Some((one.text.clone(), one.kind)),
                    _ => None,
                }
            } else {
                None
            }
        };
        self.queue_draw();
        let Some((text, kind)) = chosen else { return };
        self.cancel_hints();
        let shift = mods.contains(gdk::ModifierType::SHIFT_MASK) || key.to_unicode().is_some_and(|c| c.is_uppercase());
        if mods.contains(gdk::ModifierType::ALT_MASK) {
            self.insert_text(&text);
        } else if shift && matches!(kind, super::hints::Kind::Url | super::hints::Kind::Path | super::hints::Kind::Email) {
            let target = if kind == super::hints::Kind::Path { self.resolve_path(&text) } else { text };
            self.emit_by_name::<()>("hint-open", &[&target]);
        } else {
            self.clipboard().set_text(&text);
        }
    }

    /// `~/x`, `./x`, `src/x:12` → absolute path (keeping a `:line:col` suffix).
    fn resolve_path(&self, text: &str) -> String {
        let (path, suffix) = split_line_suffix(text);
        let p = if let Some(rest) = path.strip_prefix("~/") {
            dirs::home_dir().map(|h| h.join(rest)).unwrap_or_else(|| PathBuf::from(path))
        } else if path.starts_with('/') {
            PathBuf::from(path)
        } else {
            self.cwd().map(|c| c.join(path)).unwrap_or_else(|| PathBuf::from(path))
        };
        format!("{}{}", p.display(), suffix)
    }

    // ── Scrollbar ──────────────────────────────────────────────────────

    pub fn scroll_adjustment(&self) -> gtk::Adjustment {
        self.imp().scroll_adj.clone()
    }

    pub fn set_scrollbar(&self, bar: &gtk::Scrollbar) {
        *self.imp().scrollbar.borrow_mut() = Some(bar.clone());
        bar.set_visible(false);
    }

    fn setup_scrollbar_model(&self) {
        let weak = self.downgrade();
        self.imp().scroll_adj.connect_value_changed(move |adj| {
            let Some(t) = weak.upgrade() else { return };
            if t.imp().scroll_syncing.get() {
                return;
            }
            // Dragged by the user: value is the first visible line.
            let (history, offset, _, _) = t.imp().scroll_state.get();
            let target = history.saturating_sub(adj.value().round().max(0.0) as usize);
            let delta = target as i32 - offset as i32;
            if delta != 0 {
                t.scroll(Scroll::Delta(delta));
            }
        });
    }

    /// Called on every frame: cheap compare, the GTK update runs on idle
    /// (never touch other widgets' allocation during a snapshot).
    fn check_scrollbar(&self) {
        let imp = self.imp();
        if imp.scrollbar.borrow().is_none() {
            return;
        }
        let Some(now) = self.with_term(|t| {
            let g = t.grid();
            (g.history_size(), g.display_offset(), g.screen_lines(), t.mode().contains(TermMode::ALT_SCREEN))
        }) else {
            return;
        };
        let old = imp.scroll_state.replace(now);
        if old == now {
            return;
        }
        let scrolled = old.1 != now.1;
        let weak = self.downgrade();
        glib::idle_add_local_once(move || {
            if let Some(t) = weak.upgrade() {
                t.apply_scrollbar(now, scrolled);
            }
        });
    }

    fn apply_scrollbar(&self, (history, offset, lines, alt): (usize, usize, usize, bool), flash: bool) {
        let imp = self.imp();
        let Some(bar) = imp.scrollbar.borrow().clone() else { return };
        let enabled = state().config.borrow().scrollbar != "never";
        bar.set_visible(enabled && !alt && history > 0);
        imp.scroll_syncing.set(true);
        imp.scroll_adj.configure(
            history.saturating_sub(offset) as f64,
            0.0,
            (history + lines) as f64,
            1.0,
            lines as f64,
            lines as f64,
        );
        imp.scroll_syncing.set(false);
        if flash {
            // Show while scrolling, fade out shortly after.
            bar.add_css_class("active");
            let generation = imp.scroll_flash.get() + 1;
            imp.scroll_flash.set(generation);
            let weak = self.downgrade();
            glib::timeout_add_local_once(Duration::from_millis(1200), move || {
                if let Some(t) = weak.upgrade()
                    && t.imp().scroll_flash.get() == generation
                    && let Some(b) = t.imp().scrollbar.borrow().as_ref()
                {
                    b.remove_css_class("active");
                }
            });
        }
    }

    // ── Drag & drop ────────────────────────────────────────────────────

    fn setup_drop(&self) {
        let drop = gtk::DropTarget::new(glib::Type::INVALID, gdk::DragAction::COPY);
        drop.set_types(&[gdk::FileList::static_type(), String::static_type()]);
        let weak = self.downgrade();
        drop.connect_drop(move |_, value, _, _| {
            let Some(t) = weak.upgrade() else { return false };
            let text = if let Ok(files) = value.get::<gdk::FileList>() {
                files
                    .files()
                    .iter()
                    .map(|f| match f.path() {
                        Some(p) => shell_quote(&p.to_string_lossy()),
                        None => shell_quote(&f.uri()),
                    })
                    .collect::<Vec<_>>()
                    .join(" ")
            } else if let Ok(s) = value.get::<String>() {
                s
            } else {
                return false;
            };
            if text.is_empty() {
                return false;
            }
            t.paste_text(&format!("{text} "));
            t.grab_focus();
            true
        });
        self.add_controller(drop);
    }

    fn setup_controllers(&self) {
        self.setup_drop();
        // Keyboard + input method (dead keys, compose, ñ/á...).
        let im = gtk::IMMulticontext::new();
        im.set_use_preedit(false);
        let weak = self.downgrade();
        im.connect_commit(move |_, text| {
            if let Some(t) = weak.upgrade() {
                t.on_text_input(text);
            }
        });
        // Kitty keyboard protocol: runs before the input method, only acts
        // while an app has pushed progressive-enhancement flags.
        let kitty = gtk::EventControllerKey::new();
        kitty.set_propagation_phase(gtk::PropagationPhase::Capture);
        let weak = self.downgrade();
        kitty.connect_key_pressed(move |c, key, code, mods| {
            let Some(t) = weak.upgrade() else { return glib::Propagation::Proceed };
            // Hints and copy mode take the keyboard while active.
            if t.imp().hints.borrow().is_some() {
                if !is_modifier_key(key) {
                    t.on_hint_key(key, mods);
                }
                return glib::Propagation::Stop;
            }
            if t.imp().copy_mode.get() {
                if !is_modifier_key(key) {
                    t.on_copy_key(key, mods);
                }
                return glib::Propagation::Stop;
            }
            t.on_kitty_key(c, key, code, mods, true)
        });
        let weak = self.downgrade();
        kitty.connect_key_released(move |c, key, code, mods| {
            if let Some(t) = weak.upgrade() {
                t.on_kitty_key(c, key, code, mods, false);
            }
        });
        self.add_controller(kitty);

        let keys = gtk::EventControllerKey::new();
        keys.set_im_context(Some(&im));
        let weak = self.downgrade();
        keys.connect_key_pressed(move |_, key, _code, mods| {
            let Some(t) = weak.upgrade() else { return glib::Propagation::Proceed };
            t.on_key(key, mods)
        });
        self.add_controller(keys);
        *self.imp().im.borrow_mut() = Some(im);

        // Focus.
        let focus = gtk::EventControllerFocus::new();
        let weak = self.downgrade();
        focus.connect_enter(move |_| {
            if let Some(t) = weak.upgrade() {
                if let Some(im) = t.imp().im.borrow().as_ref() {
                    im.focus_in();
                }
                t.focus_report(true);
                t.restart_blink();
                t.queue_draw();
            }
        });
        let weak = self.downgrade();
        focus.connect_leave(move |_| {
            if let Some(t) = weak.upgrade() {
                if let Some(im) = t.imp().im.borrow().as_ref() {
                    im.focus_out();
                }
                t.focus_report(false);
                t.queue_draw();
            }
        });
        self.add_controller(focus);

        // Mouse buttons.
        let click = gtk::GestureClick::new();
        click.set_button(0);
        let weak = self.downgrade();
        click.connect_pressed(move |g, n, x, y| {
            if let Some(t) = weak.upgrade() {
                t.on_button(g, n, x, y, true);
            }
        });
        let weak = self.downgrade();
        click.connect_released(move |g, n, x, y| {
            if let Some(t) = weak.upgrade() {
                t.on_button(g, n, x, y, false);
            }
        });
        self.add_controller(click);

        // Motion.
        let motion = gtk::EventControllerMotion::new();
        let weak = self.downgrade();
        motion.connect_motion(move |c, x, y| {
            if let Some(t) = weak.upgrade() {
                t.on_motion(c.current_event_state(), x, y);
            }
        });
        let weak = self.downgrade();
        motion.connect_leave(move |_| {
            if let Some(t) = weak.upgrade()
                && t.imp().hover_link.take().is_some()
            {
                t.queue_draw();
            }
        });
        self.add_controller(motion);

        // Scroll.
        let scroll = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::VERTICAL);
        let weak = self.downgrade();
        scroll.connect_scroll(move |c, _dx, dy| {
            let Some(t) = weak.upgrade() else { return glib::Propagation::Proceed };
            t.on_scroll(c, dy)
        });
        self.add_controller(scroll);
    }

    fn focus_report(&self, focused: bool) {
        let want = self.with_term(|t| {
            t.is_focused = focused;
            t.mode().contains(TermMode::FOCUS_IN_OUT)
        });
        if want == Some(true) {
            self.write(if focused { b"\x1b[I".to_vec() } else { b"\x1b[O".to_vec() });
        }
    }

    fn before_typing(&self) {
        let imp = self.imp();
        imp.blink_on.set(true);
        self.restart_blink();
        if state().config.borrow().mouse_hide_while_typing {
            self.set_cursor_from_name(Some("none"));
        }
        // Clear selection on typing (Ghostty selection-clear-on-typing).
        self.with_term(|t| t.selection = None);
        self.scroll_to_bottom();
    }

    fn on_text_input(&self, text: &str) {
        if self.imp().exited.get() {
            return;
        }
        self.before_typing();
        self.write(text.as_bytes().to_vec());
    }

    fn on_key(&self, key: gdk::Key, mods: gdk::ModifierType) -> glib::Propagation {
        let imp = self.imp();
        if imp.exited.get() {
            // Any key closes an exited pane.
            if !matches!(
                key,
                gdk::Key::Shift_L | gdk::Key::Shift_R | gdk::Key::Control_L | gdk::Key::Control_R
            ) {
                self.emit_by_name::<()>("child-exited", &[]);
            }
            return glib::Propagation::Stop;
        }
        let m = Mods::from_gdk(mods);
        let mode = self.with_term(|t| *t.mode()).unwrap_or(TermMode::empty());
        if let Some(bytes) = input::encode_key(key, m, mode) {
            self.before_typing();
            self.write(bytes);
            return glib::Propagation::Stop;
        }
        glib::Propagation::Proceed
    }

    fn on_kitty_key(
        &self,
        c: &gtk::EventControllerKey,
        key: gdk::Key,
        code: u32,
        mods: gdk::ModifierType,
        pressed: bool,
    ) -> glib::Propagation {
        use super::kitty_keys::{self, Event, KMods, KeyInput, Out};
        let imp = self.imp();
        let event = if pressed {
            if imp.held_keys.borrow_mut().insert(code) { Event::Press } else { Event::Repeat }
        } else {
            imp.held_keys.borrow_mut().remove(&code);
            Event::Release
        };
        if imp.exited.get() {
            return glib::Propagation::Proceed;
        }
        let mode = self.with_term(|t| *t.mode()).unwrap_or(TermMode::empty());
        if !kitty_keys::active(mode) {
            return glib::Propagation::Proceed;
        }
        let unshifted = self
            .display()
            .translate_key(code, gdk::ModifierType::empty(), c.group() as i32)
            .map(|(k, ..)| k)
            .unwrap_or(key);
        let input = KeyInput {
            key,
            unshifted,
            mods: KMods {
                shift: mods.contains(gdk::ModifierType::SHIFT_MASK),
                alt: mods.contains(gdk::ModifierType::ALT_MASK),
                ctrl: mods.contains(gdk::ModifierType::CONTROL_MASK),
                super_: mods.contains(gdk::ModifierType::SUPER_MASK),
                caps: mods.contains(gdk::ModifierType::LOCK_MASK),
                num: false,
            },
            event,
        };
        match kitty_keys::encode(&input, mode) {
            Out::Bytes(b) => {
                if pressed {
                    self.before_typing();
                }
                self.write(b);
                glib::Propagation::Stop
            }
            Out::Nothing => glib::Propagation::Stop,
            Out::Legacy => glib::Propagation::Proceed,
        }
    }

    fn cell_at(&self, x: f64, y: f64) -> (usize, usize, bool) {
        let imp = self.imp();
        let fonts = imp.fonts.borrow();
        let Some(f) = fonts.as_ref() else { return (0, 0, false) };
        let (cols, lines) = imp.grid.get();
        render::pixel_to_cell(f, imp.pad.get(), x, y, cols, lines)
    }

    fn mouse_mode(&self, mods: gdk::ModifierType) -> Option<TermMode> {
        // Shift bypasses mouse reporting so you can always select text.
        if mods.contains(gdk::ModifierType::SHIFT_MASK) {
            return None;
        }
        let mode = self.with_term(|t| *t.mode())?;
        mode.intersects(TermMode::MOUSE_MODE).then_some(mode)
    }

    fn on_button(&self, g: &gtk::GestureClick, n_press: i32, x: f64, y: f64, pressed: bool) {
        let imp = self.imp();
        let button = match g.current_button() {
            1 => MouseButton::Left,
            2 => MouseButton::Middle,
            3 => MouseButton::Right,
            _ => return,
        };
        let mods = g.current_event_state();
        if pressed {
            self.grab_focus();
        }
        self.set_cursor_from_name(Some("text"));
        let (col, row, right_half) = self.cell_at(x, y);
        imp.last_cell.set((col, row));

        if let Some(mode) = self.mouse_mode(mods) {
            imp.mouse_down.set(pressed.then_some(button));
            if let Some(b) =
                input::encode_mouse(button, pressed, false, col, row, Mods::from_gdk(mods), mode)
            {
                self.write(b);
            }
            return;
        }

        let cfg = state().config.borrow().clone();
        match (button, pressed) {
            (MouseButton::Left, true) => {
                // Ctrl+click opens links.
                if mods.contains(gdk::ModifierType::CONTROL_MASK)
                    && let Some((_, _, _, url)) = self.link_at(col, row)
                {
                    let url = if url.contains("://") || url.starts_with("mailto:") {
                        url
                    } else {
                        format!("https://{url}")
                    };
                    let _ = gio::AppInfo::launch_default_for_uri(
                        &url,
                        None::<&gio::AppLaunchContext>,
                    );
                    return;
                }
                imp.selecting.set(true);
                let side = if right_half { Side::Right } else { Side::Left };
                let ty = match n_press {
                    2 => SelectionType::Semantic,
                    n if n >= 3 => SelectionType::Lines,
                    _ => SelectionType::Simple,
                };
                self.with_term(|t| {
                    let p = render::viewport_to_point(row, col, t.grid().display_offset());
                    t.selection = Some(Selection::new(ty, p, side));
                });
                if n_press >= 2 && cfg.copy_on_select {
                    self.copy_primary();
                }
                self.queue_draw();
            }
            (MouseButton::Left, false) => {
                imp.selecting.set(false);
                // Drop empty selections (simple click).
                self.with_term(|t| {
                    if t.selection.as_ref().is_some_and(|s| s.is_empty()) {
                        t.selection = None;
                    }
                });
                if cfg.copy_on_select {
                    self.copy_primary();
                }
                self.queue_draw();
            }
            (MouseButton::Middle, true) => self.paste_from(self.primary_clipboard()),
            (MouseButton::Right, true) if cfg.right_click_paste => {
                // Copy if there is a selection, otherwise paste (Ghostty-like).
                self.paste();
            }
            _ => {}
        }
    }

    fn copy_primary(&self) {
        if let Some(Some(text)) = self.with_term(|t| t.selection_to_string())
            && !text.is_empty()
        {
            self.primary_clipboard().set_text(&text);
        }
    }

    fn on_motion(&self, mods: gdk::ModifierType, x: f64, y: f64) {
        let imp = self.imp();
        self.set_cursor_from_name(Some("text"));
        let (col, row, right_half) = self.cell_at(x, y);
        let moved = imp.last_cell.get() != (col, row);
        imp.last_cell.set((col, row));

        if let Some(mode) = self.mouse_mode(mods) {
            let pressed = imp.mouse_down.get();
            let report = if pressed.is_some() {
                mode.intersects(TermMode::MOUSE_DRAG | TermMode::MOUSE_MOTION)
            } else {
                mode.contains(TermMode::MOUSE_MOTION)
            };
            if report && moved {
                let b = pressed.unwrap_or(MouseButton::None);
                if let Some(seq) =
                    input::encode_mouse(b, true, true, col, row, Mods::from_gdk(mods), mode)
                {
                    self.write(seq);
                }
            }
            return;
        }

        if imp.selecting.get() && mods.contains(gdk::ModifierType::BUTTON1_MASK) {
            let side = if right_half { Side::Right } else { Side::Left };
            self.with_term(|t| {
                let p = render::viewport_to_point(row, col, t.grid().display_offset());
                if let Some(sel) = t.selection.as_mut() {
                    sel.update(p, side);
                }
            });
            self.queue_draw();
            return;
        }

        // Link hover (ctrl held).
        let new_hover = if mods.contains(gdk::ModifierType::CONTROL_MASK) {
            self.link_at(col, row)
        } else {
            None
        };
        let changed = imp.hover_link.borrow().as_ref().map(|h| (h.0, h.1, h.2))
            != new_hover.as_ref().map(|h| (h.0, h.1, h.2));
        if new_hover.is_some() {
            self.set_cursor_from_name(Some("pointer"));
        }
        if changed {
            *imp.hover_link.borrow_mut() = new_hover;
            self.queue_draw();
        }
    }

    /// Find an OSC 8 hyperlink or a plain-text URL at a viewport cell.
    fn link_at(&self, col: usize, row: usize) -> Option<(usize, usize, usize, String)> {
        self.with_term(|t| {
            let off = t.grid().display_offset();
            let p = render::viewport_to_point(row, col, off);
            if p.line > t.bottommost_line() || p.line < t.topmost_line() {
                return None;
            }
            let grid = t.grid();
            if let Some(link) = grid[p].hyperlink() {
                // Extend over adjacent cells with the same link.
                let mut c0 = col;
                while c0 > 0 && grid[Point::new(p.line, Column(c0 - 1))].hyperlink() == Some(link.clone()) {
                    c0 -= 1;
                }
                let mut c1 = col;
                while c1 + 1 < t.columns()
                    && grid[Point::new(p.line, Column(c1 + 1))].hyperlink() == Some(link.clone())
                {
                    c1 += 1;
                }
                return Some((row, c0, c1, link.uri().to_string()));
            }
            let cells: Vec<(usize, char)> = (0..t.columns())
                .map(|c| (c, grid[Point::new(p.line, Column(c))].c))
                .collect();
            links::find_url(&cells, col).map(|(c0, c1, url)| (row, c0, c1, url))
        })
        .flatten()
    }

    fn on_scroll(&self, c: &gtk::EventControllerScroll, dy: f64) -> glib::Propagation {
        let imp = self.imp();
        let cfg = state().config.borrow().clone();
        let lines_f = if c.unit() == gdk::ScrollUnit::Surface {
            let ch = imp.fonts.borrow().as_ref().map(|f| f.cell_h as f64).unwrap_or(16.0);
            dy / ch
        } else {
            dy * cfg.mouse_scroll_multiplier
        };
        let acc = imp.scroll_accum.get() + lines_f;
        let lines = acc.trunc() as i32;
        imp.scroll_accum.set(acc - lines as f64);
        if lines == 0 {
            return glib::Propagation::Stop;
        }
        let mods = c.current_event_state();
        let mode = self.with_term(|t| *t.mode()).unwrap_or(TermMode::empty());

        if let Some(mode) = self.mouse_mode(mods) {
            let (col, row) = imp.last_cell.get();
            let b = if lines < 0 { MouseButton::WheelUp } else { MouseButton::WheelDown };
            for _ in 0..lines.unsigned_abs().min(20) {
                if let Some(seq) =
                    input::encode_mouse(b, true, false, col, row, Mods::from_gdk(mods), mode)
                {
                    self.write(seq);
                }
            }
        } else if mode.contains(TermMode::ALT_SCREEN) && mode.contains(TermMode::ALTERNATE_SCROLL)
        {
            let key = if lines < 0 { gdk::Key::Up } else { gdk::Key::Down };
            if let Some(seq) = input::encode_key(key, Mods::default(), mode) {
                for _ in 0..lines.unsigned_abs() {
                    self.write(seq.clone());
                }
            }
        } else {
            self.scroll(Scroll::Delta(-lines));
        }
        glib::Propagation::Stop
    }
}

fn regex_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if "\\.+*?()|[]{}^$#&-~".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

fn is_modifier_key(k: gdk::Key) -> bool {
    use gdk::Key as K;
    matches!(
        k,
        K::Shift_L | K::Shift_R | K::Control_L | K::Control_R | K::Alt_L | K::Alt_R | K::Super_L
            | K::Super_R | K::Meta_L | K::Meta_R | K::ISO_Level3_Shift | K::Caps_Lock
    )
}

/// Split `path:12:5` into (`path`, `:12:5`).
pub fn split_line_suffix(text: &str) -> (&str, &str) {
    let mut cut = text.len();
    for _ in 0..2 {
        match text[..cut].rfind(':') {
            Some(i) if i + 1 < cut && text[i + 1..cut].bytes().all(|b| b.is_ascii_digit()) => cut = i,
            _ => break,
        }
    }
    text.split_at(cut)
}

/// Quote a path for the shell only when needed: `my file` -> `'my file'`.
pub fn shell_quote(s: &str) -> String {
    let safe = !s.is_empty()
        && s.chars().all(|c| c.is_alphanumeric() || "/._-+=:@%,~".contains(c));
    if safe {
        s.to_string()
    } else {
        format!("'{}'", s.replace('\'', "'\\''"))
    }
}

#[cfg(test)]
mod quote_tests {
    use super::shell_quote;

    #[test]
    fn quoting() {
        assert_eq!(shell_quote("/home/b4rt/a.txt"), "/home/b4rt/a.txt");
        assert_eq!(shell_quote("/tmp/my file"), "'/tmp/my file'");
        assert_eq!(shell_quote("it's"), "'it'\\''s'");
    }

    #[test]
    fn line_suffix() {
        use super::split_line_suffix as s;
        assert_eq!(s("src/a.rs:12:5"), ("src/a.rs", ":12:5"));
        assert_eq!(s("src/a.rs:12"), ("src/a.rs", ":12"));
        assert_eq!(s("/x/y"), ("/x/y", ""));
        assert_eq!(s("a:b"), ("a:b", ""));
    }
}
