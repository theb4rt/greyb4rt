//! PTY session: spawns the shell, runs our own reader/writer threads and feeds
//! `alacritty_terminal::Term`.

use std::collections::HashMap;
use std::fs::File;
use std::io::{ErrorKind, Read, Write};
use std::os::fd::AsRawFd;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Instant;

use alacritty_terminal::event::{Event, EventListener, OnResize, WindowSize};
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::{self, ClipboardType, Term};
use alacritty_terminal::tty;
use alacritty_terminal::vte::ansi::{Processor, Rgb as VteRgb, StdSyncHandler};
use anyhow::{Context, Result};

use super::osc::{OscEvent, OscScanner};

/// Messages from the PTY threads to the GTK main loop.
pub enum PtyMsg {
    Wakeup,
    Title(String),
    ResetTitle,
    Bell,
    ClipboardStore(ClipboardType, String),
    ClipboardLoad(ClipboardType, Arc<dyn Fn(&str) -> String + Sync + Send + 'static>),
    ColorRequest(usize, Arc<dyn Fn(VteRgb) -> String + Sync + Send + 'static>),
    TextAreaSizeRequest(Arc<dyn Fn(WindowSize) -> String + Sync + Send + 'static>),
    CwdChanged,
    CommandStarted,
    CommandFinished(Option<i32>),
    Notify(String),
    /// OSC 133;A: the shell is showing a prompt and reading input.
    PromptReady,
    Exited,
}

/// Milliseconds since the process started (monotonic), for activity stamps.
pub fn now_ms() -> u64 {
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as u64 + 1
}

/// The foreground process of a terminal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForegroundProcess {
    pub pid: i32,
    pub comm: String,
    pub argv: Vec<String>,
}

#[derive(Clone)]
pub struct Listener {
    tx: async_channel::Sender<PtyMsg>,
    writer: mpsc::Sender<Vec<u8>>,
}

impl EventListener for Listener {
    fn send_event(&self, event: Event) {
        let msg = match event {
            // Answer terminal queries (DSR, DA...) directly from the I/O thread.
            Event::PtyWrite(s) => {
                // DA1: advertise sixel graphics (4) and ANSI color (22).
                let s = if s == "\x1b[?6c" { "\x1b[?62;4;22c".to_string() } else { s };
                let _ = self.writer.send(s.into_bytes());
                return;
            }
            Event::Title(t) => PtyMsg::Title(t),
            Event::ResetTitle => PtyMsg::ResetTitle,
            Event::Bell => PtyMsg::Bell,
            Event::ClipboardStore(ty, s) => PtyMsg::ClipboardStore(ty, s),
            Event::ClipboardLoad(ty, f) => PtyMsg::ClipboardLoad(ty, f),
            Event::ColorRequest(i, f) => PtyMsg::ColorRequest(i, f),
            Event::TextAreaSizeRequest(f) => PtyMsg::TextAreaSizeRequest(f),
            Event::Exit | Event::ChildExit(_) => PtyMsg::Exited,
            Event::Wakeup
            | Event::MouseCursorDirty
            | Event::CursorBlinkingChange => return,
        };
        let _ = self.tx.try_send(msg);
    }
}

/// Grid size passed to `Term`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GridSize {
    pub columns: usize,
    pub lines: usize,
}

impl Dimensions for GridSize {
    fn total_lines(&self) -> usize {
        self.lines
    }
    fn screen_lines(&self) -> usize {
        self.lines
    }
    fn columns(&self) -> usize {
        self.columns
    }
}

/// Shell-integration state collected from OSC 7 / OSC 133.
#[derive(Debug, Default)]
pub struct ShellState {
    pub cwd: Option<PathBuf>,
    /// Absolute line numbers (history_size + viewport line at the time) of prompt starts.
    pub prompts: Vec<usize>,
    pub command_started: Option<Instant>,
    /// Absolute line of the prompt before the running/last command.
    pub last_prompt_line: Option<usize>,
    /// Absolute line range (prompt .. end of output) of the last finished command.
    pub last_command: Option<(usize, usize, Option<i32>)>,
}

pub struct Shared {
    pub term: FairMutex<Term<Listener>>,
    pub shell: Mutex<ShellState>,
    /// Set when a Wakeup is queued and not yet handled by the UI.
    pub wake_pending: AtomicBool,
    /// `now_ms()` of the last byte read from the PTY.
    pub last_output: AtomicU64,
    /// Inline images (kitty graphics / sixel).
    pub graphics: Mutex<super::graphics::Graphics>,
}

pub struct SpawnOptions {
    pub shell: String,
    pub args: Vec<String>,
    pub working_directory: Option<PathBuf>,
    pub env: HashMap<String, String>,
    pub scrollback: usize,
}

pub struct Session {
    pub shared: Arc<Shared>,
    pty: tty::Pty,
    writer: mpsc::Sender<Vec<u8>>,
    pub rx: async_channel::Receiver<PtyMsg>,
}

impl Session {
    pub fn spawn(opts: SpawnOptions, size: GridSize, cell: (u16, u16)) -> Result<Self> {
        let (tx, rx) = async_channel::unbounded();
        let (wtx, wrx) = mpsc::channel::<Vec<u8>>();
        let listener = Listener { tx: tx.clone(), writer: wtx.clone() };

        let config = term::Config {
            scrolling_history: opts.scrollback,
            kitty_keyboard: true,
            ..Default::default()
        };
        let term = Term::new(config, &size, listener);
        let shared = Arc::new(Shared {
            term: FairMutex::new(term),
            shell: Mutex::new(ShellState::default()),
            wake_pending: AtomicBool::new(false),
            last_output: AtomicU64::new(0),
            graphics: Mutex::new(super::graphics::Graphics::new((cell.0 as f32, cell.1 as f32))),
        });

        let mut env = opts.env;
        env.insert("TERM".into(), "xterm-256color".into());
        env.insert("COLORTERM".into(), "truecolor".into());
        env.insert("TERM_PROGRAM".into(), "greybart".into());
        env.insert("TERM_PROGRAM_VERSION".into(), env!("CARGO_PKG_VERSION").into());
        env.insert("GREYBART".into(), "1".into());
        let tty_opts = tty::Options {
            shell: Some(tty::Shell::new(opts.shell, opts.args)),
            working_directory: opts.working_directory,
            drain_on_exit: false,
            env,
            #[cfg(target_os = "windows")]
            escape_args: false,
        };
        let ws = window_size(size, cell);
        let pty = tty::new(&tty_opts, ws, 0).context("failed to spawn shell in a PTY")?;

        let reader = pty.file().try_clone()?;
        let writer_file = pty.file().try_clone()?;

        std::thread::Builder::new()
            .name("greybart-pty-write".into())
            .spawn(move || writer_loop(writer_file, wrx))?;

        let shared_r = shared.clone();
        let replies = wtx.clone();
        std::thread::Builder::new()
            .name("greybart-pty-read".into())
            .spawn(move || reader_loop(reader, shared_r, tx, replies))?;

        Ok(Self { shared, pty, writer: wtx, rx })
    }

    pub fn write(&self, bytes: impl Into<Vec<u8>>) {
        let _ = self.writer.send(bytes.into());
    }

    pub fn resize(&mut self, size: GridSize, cell: (u16, u16)) {
        self.pty.on_resize(window_size(size, cell));
        self.shared.graphics.lock().unwrap().cell = (cell.0 as f32, cell.1 as f32);
        self.shared.term.lock().resize(size);
    }

    pub fn child_pid(&self) -> u32 {
        self.pty.child().id()
    }

    /// Current working directory: OSC 7 if reported, else `/proc/<pid>/cwd`.
    pub fn cwd(&self) -> Option<PathBuf> {
        if let Some(c) = self.shared.shell.lock().unwrap().cwd.clone() {
            return Some(c);
        }
        std::fs::read_link(format!("/proc/{}/cwd", self.child_pid())).ok()
    }

    /// Name of the foreground process (for "process running" checks).
    pub fn has_foreground_process(&self) -> bool {
        let fd = self.pty.file().as_raw_fd();
        let fg = unsafe { libc::tcgetpgrp(fd) };
        fg > 0 && fg as u32 != self.child_pid()
    }

    /// True when the line editor owns the tty (canonical mode + echo off),
    /// i.e. typed input won't be echoed raw by the kernel.
    pub fn line_editor_active(&self) -> bool {
        let fd = self.pty.file().as_raw_fd();
        let mut t: libc::termios = unsafe { std::mem::zeroed() };
        if unsafe { libc::tcgetattr(fd, &mut t) } != 0 {
            return true;
        }
        t.c_lflag & (libc::ICANON | libc::ECHO) == 0
    }

    /// The foreground process group leader, if it is not the shell itself.
    pub fn foreground_process(&self) -> Option<ForegroundProcess> {
        let fd = self.pty.file().as_raw_fd();
        let fg = unsafe { libc::tcgetpgrp(fd) };
        if fg <= 0 || fg as u32 == self.child_pid() {
            return None;
        }
        let comm = std::fs::read_to_string(format!("/proc/{fg}/comm")).ok()?.trim().to_string();
        let argv = std::fs::read(format!("/proc/{fg}/cmdline"))
            .map(|b| {
                b.split(|&c| c == 0)
                    .filter(|s| !s.is_empty())
                    .map(|s| String::from_utf8_lossy(s).into_owned())
                    .collect()
            })
            .unwrap_or_default();
        Some(ForegroundProcess { pid: fg, comm, argv })
    }
}

fn window_size(size: GridSize, cell: (u16, u16)) -> WindowSize {
    WindowSize {
        num_lines: size.lines as u16,
        num_cols: size.columns as u16,
        cell_width: cell.0,
        cell_height: cell.1,
    }
}

fn poll_fd(fd: i32, events: i16, timeout_ms: i32) -> i32 {
    let mut pfd = libc::pollfd { fd, events, revents: 0 };
    unsafe { libc::poll(&mut pfd, 1, timeout_ms) }
}

fn writer_loop(mut file: File, rx: mpsc::Receiver<Vec<u8>>) {
    let fd = file.as_raw_fd();
    for data in rx {
        let mut off = 0;
        while off < data.len() {
            match file.write(&data[off..]) {
                Ok(0) => return,
                Ok(n) => off += n,
                Err(e) if e.kind() == ErrorKind::WouldBlock => {
                    poll_fd(fd, libc::POLLOUT, 1000);
                }
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(_) => return,
            }
        }
    }
}

/// Max bytes parsed per read burst before forcing a redraw.
const MAX_BURST: usize = 1 << 20;

fn reader_loop(
    mut file: File,
    shared: Arc<Shared>,
    tx: async_channel::Sender<PtyMsg>,
    replies: mpsc::Sender<Vec<u8>>,
) {
    let fd = file.as_raw_fd();
    let mut buf = vec![0u8; 1 << 16];
    let mut parser: Processor<StdSyncHandler> = Processor::new();
    let mut scanner = OscScanner::new();

    let wake = |shared: &Shared| {
        if !shared.wake_pending.swap(true, Ordering::AcqRel) {
            let _ = tx.try_send(PtyMsg::Wakeup);
        }
    };

    'outer: loop {
        let timeout = parser
            .sync_timeout()
            .sync_timeout()
            .map(|t| t.saturating_duration_since(Instant::now()).as_millis() as i32)
            .unwrap_or(-1);
        let ready = poll_fd(fd, libc::POLLIN, timeout);
        if ready == 0 {
            // Synchronized update (mode 2026) timed out: flush it.
            parser.stop_sync(&mut *shared.term.lock());
            wake(&shared);
            continue;
        }
        if ready < 0 {
            if std::io::Error::last_os_error().kind() == ErrorKind::Interrupted {
                continue;
            }
            break;
        }

        let mut burst = 0;
        loop {
            match file.read(&mut buf) {
                Ok(0) => break 'outer,
                Ok(n) => {
                    burst += n;
                    shared.last_output.store(now_ms(), Ordering::Relaxed);
                    let chunk = &buf[..n];
                    let events = scanner.feed(chunk);
                    let mut term = shared.term.lock();
                    let mut last = 0;
                    for (end, ev) in events {
                        parser.advance(&mut *term, &chunk[last..end]);
                        last = end;
                        match ev {
                            OscEvent::Graphics(body) => {
                                let out = super::graphics::kitty::handle(
                                    &mut shared.graphics.lock().unwrap(),
                                    &term,
                                    &body,
                                );
                                if let Some(r) = out.reply {
                                    let _ = replies.send(r);
                                }
                                parser.advance(&mut *term, &out.feed);
                            }
                            OscEvent::Sixel { params, data } => {
                                if let Some(d) = super::graphics::sixel::decode(&params, &data)
                                    && let Some(img) = super::graphics::Image::from_rgba(d.width, d.height, d.rgba)
                                {
                                    let req = super::graphics::PlaceRequest {
                                        image: Arc::new(img),
                                        image_id: 0,
                                        placement_id: 0,
                                        src: None,
                                        cols: 0,
                                        rows: 0,
                                        offset: (0, 0),
                                        move_cursor: true,
                                        sixel: true,
                                    };
                                    let feed = shared.graphics.lock().unwrap().place(&term, req);
                                    parser.advance(&mut *term, &feed);
                                }
                            }
                            OscEvent::Clear(scrollback) => {
                                shared.graphics.lock().unwrap().on_clear(&term, scrollback);
                            }
                            OscEvent::Reset => shared.graphics.lock().unwrap().reset(),
                            ev => handle_osc(&shared, &term, ev, &tx),
                        }
                    }
                    parser.advance(&mut *term, &chunk[last..]);
                    drop(term);
                    if burst >= MAX_BURST {
                        break;
                    }
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                // EIO: the child closed the slave side.
                Err(_) => break 'outer,
            }
        }
        if parser.sync_timeout().sync_timeout().is_none() {
            wake(&shared);
        }
    }

    wake(&shared);
    let _ = tx.try_send(PtyMsg::Exited);
}

fn handle_osc(
    shared: &Shared,
    term: &Term<Listener>,
    ev: OscEvent,
    tx: &async_channel::Sender<PtyMsg>,
) {
    let mut sh = shared.shell.lock().unwrap();
    match ev {
        OscEvent::Cwd(p) => {
            sh.cwd = Some(p);
            let _ = tx.try_send(PtyMsg::CwdChanged);
        }
        OscEvent::PromptStart => {
            let grid = term.grid();
            let abs = grid.history_size() + grid.cursor.point.line.0.max(0) as usize;
            // Drop marks that were cleared (e.g. `clear` wiped history).
            let total = grid.total_lines();
            sh.prompts.retain(|&l| l < abs && l < total);
            sh.prompts.push(abs);
            sh.last_prompt_line = Some(abs);
            let _ = tx.try_send(PtyMsg::PromptReady);
        }
        OscEvent::CommandStart => {
            sh.command_started = Some(Instant::now());
            let _ = tx.try_send(PtyMsg::CommandStarted);
        }
        OscEvent::CommandEnd(code) => {
            if sh.command_started.is_some() {
                let grid = term.grid();
                let end = grid.history_size() + grid.cursor.point.line.0.max(0) as usize;
                if let Some(start) = sh.last_prompt_line {
                    sh.last_command = Some((start, end, code));
                }
                let _ = tx.try_send(PtyMsg::CommandFinished(code));
            }
        }
        OscEvent::Notify(text) => {
            let _ = tx.try_send(PtyMsg::Notify(text));
        }
        OscEvent::Graphics(_) | OscEvent::Sixel { .. } | OscEvent::Clear(_) | OscEvent::Reset => {}
    }
}
