//! GR3YB4RT — a hacker terminal in Rust for Arch Linux, Wayland, GNOME and NVIDIA.

mod config;
mod control_center;
mod dev;
mod i18n;
mod keybinds;
mod logo;
mod palette;
mod quick;
mod session;
mod settings;
mod shell_integration;
mod split;
mod state;
mod terminal;
mod theme;
mod theme_picker;
mod window;

use std::cell::RefCell;
use std::rc::Rc;
use std::path::PathBuf;

use adw::prelude::*;
use gtk::{gio, glib};

use crate::config::Config;
use crate::terminal::LaunchOptions;
use crate::window::Window;

pub const APP_ID: &str = "dev.b4rt.Greybart";

const HELP: &str = "\
GR3YB4RT — terminal hacker en Rust

Uso: greybart [opciones] [-e comando args...]

  -e, --command CMD...         Ejecuta CMD en lugar del shell (resto de argumentos)
  -d, --working-directory DIR  Directorio inicial
      --quick                  Muestra/oculta la quick terminal
      --install-quick-shortcut [ATAJO]
                               Registra en GNOME un atajo global (por defecto <Control>grave)
                               que ejecuta `greybart --quick`
  -v, --version                Muestra la versión
  -h, --help                   Muestra esta ayuda

Config: ~/.config/greybart/config.toml (se crea en el primer arranque)
";

#[derive(Debug, Default, PartialEq)]
struct Cli {
    quick: bool,
    working_directory: Option<PathBuf>,
    command: Option<Vec<String>>,
}

fn parse_args(args: &[String]) -> Result<Cli, String> {
    let mut cli = Cli::default();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--quick" => cli.quick = true,
            "-d" | "--working-directory" => {
                i += 1;
                let dir = args.get(i).ok_or("--working-directory necesita un directorio")?;
                cli.working_directory = Some(PathBuf::from(dir));
            }
            s if s.starts_with("--working-directory=") => {
                cli.working_directory = Some(PathBuf::from(&s["--working-directory=".len()..]));
            }
            "-e" | "--command" => {
                let rest: Vec<String> = args[i + 1..].to_vec();
                if rest.is_empty() {
                    return Err("-e necesita un comando".into());
                }
                cli.command = Some(rest);
                break;
            }
            other => return Err(format!("opción desconocida: {other} (usa --help)")),
        }
        i += 1;
    }
    Ok(cli)
}

thread_local! {
    static STARTUP_ERRORS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

fn main() -> glib::ExitCode {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();

    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("-h" | "--help") => {
            print!("{HELP}");
            return glib::ExitCode::SUCCESS;
        }
        Some("-v" | "--version") => {
            println!("GR3YB4RT {}", env!("CARGO_PKG_VERSION"));
            return glib::ExitCode::SUCCESS;
        }
        Some("--install-quick-shortcut") => {
            let binding = args.get(2).map(String::as_str).unwrap_or("<Control>grave");
            return match quick::install_gnome_shortcut(binding) {
                Ok(()) => glib::ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("error: {e:#}");
                    glib::ExitCode::FAILURE
                }
            };
        }
        _ => {}
    }
    if let Err(e) = parse_args(&args[1..]) {
        eprintln!("greybart: {e}");
        return glib::ExitCode::FAILURE;
    }

    let (cfg, cfg_err) = Config::load();
    // Pick the GSK renderer before GTK initializes (respect an explicit env var).
    if cfg.renderer != "auto" && std::env::var_os("GSK_RENDERER").is_none() {
        // SAFETY: single-threaded at this point, before GTK starts.
        unsafe { std::env::set_var("GSK_RENDERER", &cfg.renderer) };
    }

    let mut flags = gio::ApplicationFlags::HANDLES_COMMAND_LINE;
    if std::env::var_os("GREYBART_DEBUG_SNAPSHOT").is_some() {
        // Test runs must never talk to the user's running instance.
        flags |= gio::ApplicationFlags::NON_UNIQUE;
    }
    let app = adw::Application::builder().application_id(APP_ID).flags(flags).build();

    let cfg_cell = RefCell::new(Some((cfg, cfg_err)));
    app.connect_startup(move |app| {
        let Some((cfg, err)) = cfg_cell.borrow_mut().take() else { return };
        adw::StyleManager::default().set_color_scheme(adw::ColorScheme::ForceDark);
        let mut errors = state::init(cfg);
        if let Some(e) = err {
            errors.insert(0, format!("config.toml: {e}"));
        }
        STARTUP_ERRORS.with(|s| *s.borrow_mut() = errors);
        watch_config();
        dev::init();
        session::start_autosave();
        logo::sync_system_icon();
        // Notification click → focus that terminal.
        let focus = gio::SimpleAction::new("focus-terminal", Some(glib::VariantTy::UINT64));
        focus.connect_activate(|_, v| {
            if let Some(id) = v.and_then(|v| v.get::<u64>()) {
                dev::agents::focus_terminal(id);
            }
        });
        app.add_action(&focus);
    });

    app.connect_command_line(|app, cmdline| {
        let args: Vec<String> = cmdline
            .arguments()
            .iter()
            .skip(1)
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        let cli = match parse_args(&args) {
            Ok(c) => c,
            Err(e) => {
                eprintln!("greybart: {e}");
                return glib::ExitCode::FAILURE;
            }
        };
        if cli.quick {
            quick::toggle(app);
            return glib::ExitCode::SUCCESS;
        }
        let plain = cli.command.is_none() && cli.working_directory.is_none();
        let launch = LaunchOptions {
            working_directory: cli.working_directory.or_else(|| cmdline.cwd()),
            command: cli.command,
            ..Default::default()
        };
        // First window of the app, no explicit command/folder: restore the
        // last session (debug snapshot runs start clean unless asked).
        let debug_clean = std::env::var_os("GREYBART_DEBUG_SNAPSHOT").is_some()
            && std::env::var_os("GREYBART_DEBUG_RESTORE").is_none();
        let restored = if plain && !debug_clean && window::all_windows().is_empty() {
            session::restore(app)
        } else {
            Vec::new()
        };
        for r in restored.iter().skip(1) {
            r.win.present();
        }
        let w = match restored.into_iter().next() {
            Some(w) => w,
            None => Window::new(app, launch, false),
        };
        w.win.present();
        for e in STARTUP_ERRORS.with(|s| std::mem::take(&mut *s.borrow_mut())) {
            w.toast(&e);
        }
        debug_snapshot(app, &w);
        glib::ExitCode::SUCCESS
    });

    app.run()
}

/// Development aid: `GREYBART_DEBUG_INPUT` is typed into the first terminal
/// after 2s, `GREYBART_DEBUG_SNAPSHOT=/path.png` saves a PNG of the window
/// after `GREYBART_DEBUG_DELAY` ms (default 5000), then the app quits.
fn debug_snapshot(app: &adw::Application, w: &std::rc::Rc<Window>) {
    use std::time::Duration;
    if let Ok(input) = std::env::var("GREYBART_DEBUG_INPUT") {
        let w2 = w.clone();
        glib::timeout_add_local_once(Duration::from_millis(2000), move || {
            if let Some(t) = w2.current_terminal() {
                t.write(input.replace("\\n", "\r").into_bytes());
            }
        });
    }
    if let Ok(actions) = std::env::var("GREYBART_DEBUG_ACTIONS") {
        let w2 = w.clone();
        glib::timeout_add_local_once(Duration::from_millis(1200), move || {
            run_debug_actions(w2, actions.split(';').map(String::from).collect());
        });
    }
    if let Ok(q) = std::env::var("GREYBART_DEBUG_SEARCH") {
        let w2 = w.clone();
        glib::timeout_add_local_once(Duration::from_millis(3500), move || {
            if let Some(t) = w2.current_terminal() {
                t.start_search();
                t.set_search_query(&q);
            }
        });
    }
    let Ok(path) = std::env::var("GREYBART_DEBUG_SNAPSHOT") else { return };
    if std::env::var("GREYBART_DEBUG_TARGET").as_deref() == Ok("cc-window") {
        // Popovers can't open without real input on Wayland: render the
        // Control Center content inside a plain window instead.
        let pop = control_center::build(w);
        let content = pop.child().expect("cc content");
        pop.set_child(None::<&gtk::Widget>);
        let frame = gtk::Box::new(gtk::Orientation::Vertical, 0);
        frame.add_css_class("greybart-cc-debug");
        frame.append(&content);
        let dw = gtk::Window::new();
        dw.add_css_class("greybart");
        dw.set_child(Some(&frame));
        dw.present();
        let app = app.clone();
        let path2 = path.clone();
        glib::timeout_add_local_once(Duration::from_millis(2500), move || {
            let paintable = gtk::WidgetPaintable::new(Some(&frame));
            let snap = gtk::Snapshot::new();
            paintable.snapshot(&snap, frame.width() as f64, frame.height() as f64);
            if let (Some(node), Some(r)) = (snap.to_node(), dw.renderer()) {
                let _ = r.render_texture(&node, None).save_to_png(&path2);
                eprintln!("snapshot saved to {path2}");
            }
            app.quit();
        });
        return;
    }
    // Freeze-free captures: animations don't run in occluded windows.
    if let Some(s) = gtk::Settings::default() {
        s.set_gtk_enable_animations(false);
    }
    let delay = std::env::var("GREYBART_DEBUG_DELAY").ok().and_then(|d| d.parse().ok()).unwrap_or(5000);
    let w2 = w.clone();
    let app = app.clone();
    glib::timeout_add_local_once(Duration::from_millis(delay), move || {
        let win = &w2.win;
        let target: gtk::Widget = if std::env::var("GREYBART_DEBUG_TARGET").as_deref() == Ok("popover") {
            w2.popover_content().unwrap_or_else(|| win.clone().upcast())
        } else {
            win.clone().upcast()
        };
        if std::env::var("GREYBART_DEBUG_TARGET").as_deref() == Ok("cc-window") {
            return;
        }
        let (width, height) = (target.width(), target.height());
        if width == 0 || height == 0 {
            eprintln!("snapshot target has no size (mapped: {})", target.is_mapped());
        }
        let paintable = gtk::WidgetPaintable::new(Some(&target));
        let snap = gtk::Snapshot::new();
        paintable.snapshot(&snap, width as f64, height as f64);
        if let (Some(node), Some(renderer)) = (snap.to_node(), win.renderer()) {
            let tex = renderer.render_texture(&node, None);
            match tex.save_to_png(&path) {
                Ok(()) => eprintln!("snapshot saved to {path}"),
                Err(e) => eprintln!("snapshot failed: {e}"),
            }
        }
        app.quit();
    });
}

/// Hot-reload config.toml when it changes on disk.
fn watch_config() {
    let Some(path) = config::config_path() else { return };
    let file = gio::File::for_path(&path);
    match file.monitor_file(gio::FileMonitorFlags::NONE, gio::Cancellable::NONE) {
        Ok(monitor) => {
            monitor.connect_changed(|_, _, _, ev| {
                if matches!(ev, gio::FileMonitorEvent::ChangesDoneHint | gio::FileMonitorEvent::Created)
                    && !config::recently_self_written()
                {
                    window::reload_config();
                }
            });
            // Keep the monitor alive for the life of the process.
            std::mem::forget(monitor);
        }
        Err(e) => log::warn!("cannot watch config: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn cli_parsing() {
        assert_eq!(parse_args(&[]).unwrap(), Cli::default());
        assert!(parse_args(&s(&["--quick"])).unwrap().quick);
        let c = parse_args(&s(&["-d", "/tmp", "-e", "htop", "-d"])).unwrap();
        assert_eq!(c.working_directory, Some("/tmp".into()));
        assert_eq!(c.command, Some(s(&["htop", "-d"])));
        assert!(parse_args(&s(&["--nope"])).is_err());
        assert!(parse_args(&s(&["-e"])).is_err());
    }
}

/// Debug: run `;`-separated actions; `wait:<ms>` pauses before the rest.
fn run_debug_actions(w2: Rc<Window>, mut actions: Vec<String>) {
    while !actions.is_empty() {
        let a = actions.remove(0);
        let a = a.trim();
        if a.is_empty() {
            continue;
        }
        if let Some(ms) = a.strip_prefix("wait:").and_then(|m| m.parse::<u64>().ok()) {
            glib::timeout_add_local_once(std::time::Duration::from_millis(ms), move || run_debug_actions(w2, actions));
            return;
        }
        if let Some(q) = a.strip_prefix("aicmd:") {
            if let Some(e) = dev::ai::ask::command_dialog(&w2) {
                e.set_text(q);
                e.emit_activate();
            }
            continue;
        }
        if let Some(text) = a.strip_prefix("type:") {
            if let Some(t) = w2.current_terminal() {
                t.write(text.replace("\\n", "\r").into_bytes());
            }
            continue;
        }

        // `profile:<name>:tab|right|down` opens a DEV profile.
        if let Some(rest) = a.strip_prefix("profile:") {
            let (name, place) = rest.rsplit_once(':').unwrap_or((rest, "tab"));
            let place = match place {
                "right" => dev::profiles::Place::Split(keybinds::Dir::Right),
                "down" => dev::profiles::Place::Split(keybinds::Dir::Down),
                _ => dev::profiles::Place::Tab,
            };
            dev::profiles::open(&w2, name, place);
            continue;
        }
        // `key:<gdk key name>` (e.g. key:k, key:V, key:Escape) → copy mode / hints.
        if let Some(name) = a.strip_prefix("key:") {
            if let (Some(t), Some(k)) = (w2.current_terminal(), gtk::gdk::Key::from_name(name)) {
                let shift = k.to_unicode().is_some_and(|c| c.is_uppercase());
                let m = if shift { gtk::gdk::ModifierType::SHIFT_MASK } else { gtk::gdk::ModifierType::empty() };
                t.debug_key(k, m);
            }
            continue;
        }
        if a == "save_session" {
            session::save(&window::all_windows());
            continue;
        }
        if a == "close_tab_now" {
            w2.dispatch(&keybinds::Action::CloseTab);
            continue;
        }
        if a == "save_workspace" {
            dev::projects::save_current_tab(&w2);
            continue;
        }
        if let Some(name) = a.strip_prefix("workspace:") {
            match dev::store::get().workspaces.into_iter().find(|ws| ws.name == name) {
                Some(ws) => dev::projects::open_workspace(&w2, &ws),
                None => eprintln!("debug: no workspace {name}"),
            }
            continue;
        }
        match keybinds::Action::parse(a) {
            Ok(action) => w2.dispatch(&action),
            Err(e) => eprintln!("debug action: {e}"),
        }
    }
}

