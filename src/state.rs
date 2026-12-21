//! Process-wide UI state (GTK main thread only).

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gtk::glib;
use gtk::prelude::*;

use crate::config::Config;
use crate::keybinds::{Action, Trigger};
use crate::terminal::TerminalWidget;
use crate::theme::{self, Theme};

pub struct State {
    pub config: RefCell<Config>,
    pub theme: RefCell<Theme>,
    /// Effective background opacity (changed live by shortcuts).
    pub opacity: Cell<f64>,
    /// Opacity to restore when toggling transparency back on.
    pub saved_opacity: Cell<f64>,
    pub keybinds: RefCell<Vec<(Trigger, Action)>>,
    pub font_generation: Cell<u64>,
    terminals: RefCell<Vec<glib::WeakRef<TerminalWidget>>>,
    css: gtk::CssProvider,
}

thread_local! {
    static STATE: RefCell<Option<Rc<State>>> = const { RefCell::new(None) };
}

pub fn init(config: Config) -> Vec<String> {
    let (binds, errors) = config.keybindings();
    let theme = theme::find_theme(&config.theme);
    let opacity = config.background_opacity;
    let state = Rc::new(State {
        config: RefCell::new(config),
        theme: RefCell::new(theme),
        opacity: Cell::new(opacity),
        saved_opacity: Cell::new(if opacity < 1.0 { opacity } else { 0.88 }),
        keybinds: RefCell::new(binds),
        font_generation: Cell::new(1),
        terminals: RefCell::new(Vec::new()),
        css: gtk::CssProvider::new(),
    });
    if let Some(display) = gtk::gdk::Display::default() {
        gtk::style_context_add_provider_for_display(
            &display,
            &state.css,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }
    STATE.with(|s| *s.borrow_mut() = Some(state.clone()));
    state.refresh_css();
    errors
}

pub fn state() -> Rc<State> {
    STATE.with(|s| s.borrow().clone().expect("state initialized"))
}

impl State {
    pub fn register(&self, t: &TerminalWidget) {
        let mut v = self.terminals.borrow_mut();
        v.retain(|w| w.upgrade().is_some());
        v.push(t.downgrade());
    }

    pub fn terminals(&self) -> Vec<TerminalWidget> {
        self.terminals.borrow().iter().filter_map(|w| w.upgrade()).collect()
    }

    /// Redraw every terminal (theme/opacity change).
    pub fn redraw_all(&self, clear_cache: bool) {
        for t in self.terminals() {
            t.refresh_style(clear_cache);
        }
    }

    pub fn set_theme(&self, theme: Theme) {
        *self.theme.borrow_mut() = theme;
        self.refresh_css();
        self.redraw_all(true);
        crate::window::refresh_logos();
    }

    pub fn set_opacity(&self, o: f64) {
        let o = o.clamp(0.0, 1.0);
        self.opacity.set(o);
        if o < 1.0 {
            self.saved_opacity.set(o);
        }
        self.refresh_css();
        self.redraw_all(false);
    }

    pub fn toggle_transparency(&self) {
        if self.opacity.get() < 1.0 {
            self.saved_opacity.set(self.opacity.get());
            self.opacity.set(1.0);
        } else {
            self.opacity.set(self.saved_opacity.get());
        }
        self.refresh_css();
        self.redraw_all(false);
    }

    pub fn apply_config(&self, config: Config) -> Vec<String> {
        let (binds, errors) = config.keybindings();
        *self.keybinds.borrow_mut() = binds;
        *self.theme.borrow_mut() = theme::find_theme(&config.theme);
        self.opacity.set(config.background_opacity);
        if config.background_opacity < 1.0 {
            self.saved_opacity.set(config.background_opacity);
        }
        *self.config.borrow_mut() = config;
        self.font_generation.set(self.font_generation.get() + 1);
        self.refresh_css();
        for t in self.terminals() {
            t.reload_config();
        }
        errors
    }

    /// Window chrome colors follow the active theme and opacity.
    pub fn refresh_css(&self) {
        let t = self.theme.borrow();
        let o = self.opacity.get();
        // Chrome is a bit more opaque than the terminal so tabs stay legible.
        let chrome_alpha = (o + (1.0 - o) * 0.5).min(1.0);
        let tb = t.titlebar;
        let css = format!(
            r#"
window.greyb4rt, window.greyb4rt.background {{
  background: transparent;
  color: {fg};
}}
window.greyb4rt .greyb4rt-chrome,
window.greyb4rt .greyb4rt-chrome:backdrop,
window.greyb4rt headerbar,
window.greyb4rt headerbar:backdrop,
window.greyb4rt:backdrop headerbar,
window.greyb4rt:backdrop .greyb4rt-chrome {{
  background: rgba({r},{g},{b},{ca});
  color: {fg};
  box-shadow: none;
  filter: none;
  opacity: 1;
}}
window.greyb4rt tabbar tab:selected {{
  background: alpha({accent}, 0.22);
}}
window.greyb4rt tabbar tab:selected label {{ color: {fg}; }}
window.greyb4rt tabbar tab {{ color: alpha({fg}, 0.7); }}
window.greyb4rt paned > separator {{
  background: {div};
  min-width: 1px;
  min-height: 1px;
}}
window.greyb4rt .greyb4rt-search {{
  background: rgba({r},{g},{b},0.95);
  border: 1px solid {accent};
  border-radius: 8px;
  padding: 4px;
  margin: 8px;
}}
window.greyb4rt .greyb4rt-search entry {{ color: {fg}; }}
window.greyb4rt .greyb4rt-search .match-count {{ color: alpha({fg}, 0.7); margin: 0 6px; }}
window.greyb4rt.quick {{ border-radius: 0; }}
.greyb4rt-theme-swatch {{ border-radius: 3px; min-width: 14px; min-height: 14px; }}

/* ── Command pill (header center) ── */
window.greyb4rt .greyb4rt-command-pill {{
  border-radius: 999px;
  padding: 2px 14px;
  min-height: 30px;
  background: alpha({fg}, 0.05);
  border: 1px solid alpha({accent}, 0.28);
  box-shadow: inset 0 0 12px alpha({accent}, 0.06);
  transition: all 150ms ease;
}}
window.greyb4rt .greyb4rt-command-pill:hover {{
  background: alpha({accent}, 0.14);
  border-color: alpha({accent}, 0.7);
  box-shadow: 0 0 14px alpha({accent}, 0.35), inset 0 0 12px alpha({accent}, 0.12);
}}
window.greyb4rt .greyb4rt-command-pill .title {{ font-weight: 700; font-size: 10pt; }}
window.greyb4rt .greyb4rt-command-pill .subtitle {{ font-size: 8pt; opacity: 0.6; }}
window.greyb4rt .greyb4rt-pill-glyph {{
  color: {accent};
  font-family: "{font}";
  font-size: 12pt;
  text-shadow: 0 0 8px alpha({accent}, 0.8);
}}
window.greyb4rt .greyb4rt-pill-kbd {{
  font-family: "{font}";
  font-size: 8pt;
  padding: 1px 6px;
  border-radius: 6px;
  background: alpha({fg}, 0.08);
  color: alpha({fg}, 0.6);
}}
window.greyb4rt .greyb4rt-header-btn {{
  border-radius: 10px;
  min-width: 34px;
  min-height: 30px;
}}
window.greyb4rt .greyb4rt-header-btn:hover {{
  background: alpha({accent}, 0.18);
  color: {accent};
}}
@keyframes greyb4rt-pulse {{
  from {{ text-shadow: 0 0 4px alpha({accent}, 0.55), 0 0 10px alpha({accent}, 0.25); }}
  to   {{ text-shadow: 0 0 8px alpha({accent}, 1.0), 0 0 20px alpha({accent}, 0.6); }}
}}
window.greyb4rt .greyb4rt-cc-button > button {{
  padding: 0 9px;
  border-radius: 10px;
  border: 1px solid alpha({accent}, 0.35);
  background: alpha({accent}, 0.08);
}}
window.greyb4rt .greyb4rt-monogram {{
  font-family: "{font}";
  font-weight: 900;
  font-size: 11pt;
  letter-spacing: 1px;
  color: {accent};
  text-shadow: 0 0 6px alpha({accent}, 0.7);
}}
window.greyb4rt .greyb4rt-cc-button > button:hover .greyb4rt-monogram,
window.greyb4rt .greyb4rt-cc-button > button:checked .greyb4rt-monogram {{
  animation: greyb4rt-pulse 900ms ease-in-out infinite alternate;
}}
window.greyb4rt .greyb4rt-cc-button > button:hover {{
  background: alpha({accent}, 0.18);
  border-color: {accent};
  box-shadow: 0 0 12px alpha({accent}, 0.45);
}}
window.greyb4rt .greyb4rt-cc-button > button:checked {{
  background: alpha({accent}, 0.25);
  color: {accent};
  box-shadow: 0 0 12px alpha({accent}, 0.45);
}}

/* ── Control Center ── */
popover.greyb4rt-cc > contents, .greyb4rt-cc-debug {{
  background: rgba({r},{g},{b},0.97);
  border: 1px solid alpha({accent}, 0.35);
  border-radius: 18px;
  box-shadow: 0 12px 40px rgba(0,0,0,0.6), 0 0 24px alpha({accent}, 0.18);
  padding: 0;
  color: {fg};
}}
.greyb4rt-cc-brand {{
  font-family: "{font}";
  font-weight: 900;
  font-size: 18pt;
  letter-spacing: 6px;
  color: {accent};
  text-shadow: 0 0 10px alpha({accent}, 0.7), 0 0 22px alpha({accent}, 0.35);
}}
.greyb4rt-cc-section {{
  font-family: "{font}";
  font-size: 8pt;
  font-weight: 800;
  letter-spacing: 2px;
  color: alpha({fg}, 0.55);
  margin-top: 2px;
}}
.greyb4rt-tile {{
  border-radius: 14px;
  padding: 9px 6px;
  background: alpha({fg}, 0.05);
  border: 1px solid alpha({fg}, 0.06);
  transition: all 120ms ease;
}}
.greyb4rt-tile:hover {{
  background: alpha({accent}, 0.18);
  border-color: alpha({accent}, 0.6);
  box-shadow: 0 0 14px alpha({accent}, 0.3);
  color: {accent};
}}
.greyb4rt-cc-card {{
  border-radius: 14px;
  padding: 12px 14px;
  background: alpha({fg}, 0.04);
  border: 1px solid alpha({fg}, 0.06);
}}
.greyb4rt-cc-card scale trough highlight {{ background: {accent}; }}
.greyb4rt-cc-card switch:checked {{ background: {accent}; }}
.greyb4rt-theme-card {{
  border-radius: 12px;
  padding: 6px;
  background: alpha({fg}, 0.04);
  border: 2px solid transparent;
}}
.greyb4rt-theme-card:hover {{ border-color: alpha({accent}, 0.45); }}
.greyb4rt-theme-card.selected {{
  border-color: {accent};
  box-shadow: 0 0 12px alpha({accent}, 0.45);
}}
.greyb4rt-cc-foot {{
  border-radius: 10px;
  min-height: 34px;
  background: alpha({fg}, 0.05);
}}
.greyb4rt-cc-foot:hover {{ background: alpha({accent}, 0.2); color: {accent}; }}
.greyb4rt-dev toggle-group > toggle:checked,
popover.greyb4rt-cc toggle-group > toggle:checked,
.greyb4rt-cc-debug toggle-group > toggle:checked {{
  background: {accent};
  color: {bg};
  font-weight: 800;
  box-shadow: 0 0 10px alpha({accent}, 0.6);
}}

/* ── Dialogs (settings, theme picker, about) follow the theme ── */
window.greyb4rt dialog sheet,
window.greyb4rt dialog floating-sheet {{
  background: rgba({r},{g},{b},0.98);
  color: {fg};
  border: 1px solid alpha({accent}, 0.3);
  box-shadow: 0 16px 48px rgba(0,0,0,0.6), 0 0 24px alpha({accent}, 0.15);
}}
window.greyb4rt dialog .boxed-list,
window.greyb4rt dialog preferencesgroup .boxed-list {{
  background: alpha({fg}, 0.045);
  border: 1px solid alpha({fg}, 0.06);
  border-radius: 14px;
  box-shadow: none;
}}
window.greyb4rt dialog row:hover {{ background: alpha({accent}, 0.08); }}
window.greyb4rt dialog switch:checked,
window.greyb4rt dialog checkbutton check:checked {{ background: {accent}; }}
window.greyb4rt dialog viewswitcher button:checked,
window.greyb4rt dialog viewswitcherbar button:checked {{
  background: alpha({accent}, 0.22);
  color: {accent};
}}
window.greyb4rt dialog .suggested-action {{ background: {accent}; color: {bg}; }}
window.greyb4rt dialog spinbutton button:hover {{ background: alpha({accent}, 0.25); }}

/* ── Overlay scrollbar ── */
.greyb4rt-scrollbar {{
  background: transparent;
  opacity: 0;
  transition: opacity 250ms ease;
  margin: 2px;
}}
.greyb4rt-scrollbar.active, .greyb4rt-scrollbar:hover {{ opacity: 1; }}
.greyb4rt-scrollbar slider {{
  margin: 0;
  min-height: 24px;
  min-width: 6px;
  border-radius: 999px;
  background: alpha({accent}, 0.55);
  border: none;
}}
.greyb4rt-scrollbar:hover slider {{ min-width: 9px; background: alpha({accent}, 0.8); }}

/* ── DEV panel ── */
window.greyb4rt .greyb4rt-dev-button {{
  padding: 0 8px;
  border-radius: 10px;
  border: 1px solid alpha({accent}, 0.35);
  background: alpha({accent}, 0.08);
}}
window.greyb4rt .greyb4rt-dev-button:hover {{
  background: alpha({accent}, 0.18);
  border-color: {accent};
  box-shadow: 0 0 12px alpha({accent}, 0.45);
}}
window.greyb4rt .greyb4rt-dev-button:hover .greyb4rt-monogram,
window.greyb4rt .greyb4rt-dev-button:checked .greyb4rt-monogram {{
  animation: greyb4rt-pulse 900ms ease-in-out infinite alternate;
}}
window.greyb4rt .greyb4rt-dev-button:checked {{
  background: alpha({accent}, 0.25);
  box-shadow: 0 0 12px alpha({accent}, 0.45);
}}
.greyb4rt-dev {{
  background: rgba({r},{g},{b},0.97);
  border-left: 1px solid alpha({accent}, 0.3);
  color: {fg};
}}
.greyb4rt-dev-brand {{
  font-family: "{font}";
  font-weight: 900;
  font-size: 13pt;
  letter-spacing: 3px;
  color: {accent};
  text-shadow: 0 0 10px alpha({accent}, 0.7);
}}
.greyb4rt-dev viewswitcher button:checked {{ background: alpha({accent}, 0.22); color: {accent}; }}
.greyb4rt-dev-card {{
  border-radius: 14px;
  padding: 10px 12px;
  background: alpha({fg}, 0.045);
  border: 1px solid alpha({fg}, 0.07);
}}
.greyb4rt-dev-card.selected {{ border-color: {accent}; box-shadow: 0 0 10px alpha({accent}, 0.35); }}
button.greyb4rt-dev-card:hover {{ border-color: alpha({accent}, 0.6); background: alpha({accent}, 0.1); }}
.greyb4rt-dev-title {{ font-weight: 700; }}
.greyb4rt-dev-sub {{ font-size: 9pt; color: alpha({fg}, 0.6); }}
.greyb4rt-dev-chip, .greyb4rt-dev-action {{
  border-radius: 10px;
  background: alpha({fg}, 0.06);
  padding: 4px 8px;
}}
.greyb4rt-dev-chip:hover, .greyb4rt-dev-action:hover {{ background: alpha({accent}, 0.2); color: {accent}; }}
.greyb4rt-dev-action {{ min-height: 34px; font-weight: 700; }}
.greyb4rt-dev-toggle {{
  border-radius: 999px;
  padding: 1px 10px;
  font-size: 9pt;
  background: alpha({fg}, 0.05);
}}
.greyb4rt-dev-toggle:checked {{ background: alpha({accent}, 0.3); color: {accent}; }}
.greyb4rt-agent-needs {{ color: {accent}; text-shadow: 0 0 8px {accent}; font-size: 13pt; }}
.greyb4rt-online {{ color: #2bd97c; text-shadow: 0 0 6px #2bd97c; }}
.greyb4rt-offline {{ color: alpha({fg}, 0.3); }}
.greyb4rt-warn {{ color: #ffb347; font-size: 9pt; }}
.greyb4rt-bubble {{ border-radius: 12px; padding: 8px 10px; }}
.greyb4rt-bubble-user {{ background: alpha({accent}, 0.16); margin-left: 24px; }}
.greyb4rt-bubble-assistant {{ background: alpha({fg}, 0.05); margin-right: 12px; }}
.greyb4rt-bubble-system {{ background: alpha(#ffb347, 0.12); }}
.greyb4rt-code {{
  font-family: "{font}";
  font-size: 10pt;
  padding: 6px 8px;
  border-radius: 8px;
  background: rgba(0,0,0,0.35);
  color: {fg};
}}

/* ── Command palette ── */
dialog.greyb4rt-palette sheet, dialog.greyb4rt-palette floating-sheet {{
  background: rgba({r},{g},{b},0.98);
  border: 1px solid alpha({accent}, 0.4);
  border-radius: 18px;
  box-shadow: 0 16px 48px rgba(0,0,0,0.65), 0 0 28px alpha({accent}, 0.2);
}}
.greyb4rt-palette-entry {{
  min-height: 42px;
  font-size: 13pt;
  border-radius: 12px;
  background: alpha({fg}, 0.06);
}}
.greyb4rt-palette-entry:focus-within {{
  box-shadow: 0 0 0 2px alpha({accent}, 0.8), 0 0 14px alpha({accent}, 0.3);
}}
.greyb4rt-palette-list {{ background: transparent; }}
.greyb4rt-palette-list row {{ border-radius: 10px; margin: 1px 0; }}
.greyb4rt-palette-list row:selected {{
  background: alpha({accent}, 0.22);
  box-shadow: inset 3px 0 0 {accent};
}}
"#,
            fg = t.foreground.to_hex(),
            r = tb.r,
            g = tb.g,
            b = tb.b,
            ca = chrome_alpha,
            accent = t.accent.to_hex(),
            div = t.split_divider.to_hex(),
            bg = t.background.to_hex(),
            font = self.config.borrow().font_family,
        );
        self.css.load_from_string(&css);
    }
}
