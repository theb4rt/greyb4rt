//! Control Center: the popover behind the header's grid button.
//! Quick-action tiles, language switch, live appearance controls and a theme
//! gallery. Rebuilt every time it opens so it always reflects current state.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use adw::prelude::*;
use gtk::glib;

use crate::i18n::{Lang, lang, tr};
use crate::keybinds::{Action, Dir};
use crate::settings;
use crate::state::state;
use crate::theme::{self, Theme};
use crate::window::Window;

fn section_title(text: &str) -> gtk::Label {
    let l = gtk::Label::new(Some(&text.to_uppercase()));
    l.set_xalign(0.0);
    l.add_css_class("greyb4rt-cc-section");
    l
}

fn tile(icon: &str, label: &str, win: &Rc<Window>, pop: &gtk::Popover, action: Action) -> gtk::Button {
    let b = gtk::Button::new();
    b.add_css_class("greyb4rt-tile");
    let content = gtk::Box::new(gtk::Orientation::Vertical, 6);
    let img = gtk::Image::from_icon_name(icon);
    img.set_pixel_size(20);
    let l = gtk::Label::new(Some(label));
    l.set_wrap(true);
    l.set_justify(gtk::Justification::Center);
    l.add_css_class("caption");
    content.append(&img);
    content.append(&l);
    b.set_child(Some(&content));
    let w = Rc::downgrade(win);
    let p = pop.downgrade();
    b.connect_clicked(move |_| {
        if let Some(p) = p.upgrade() {
            p.popdown();
        }
        if let Some(w) = w.upgrade() {
            let a = action.clone();
            glib::idle_add_local_once(move || w.dispatch(&a));
        }
    });
    b
}

/// A miniature terminal preview drawn with the theme's colors.
pub fn theme_preview(t: &Theme, width: i32, height: i32) -> gtk::DrawingArea {
    let area = gtk::DrawingArea::new();
    area.set_content_width(width);
    area.set_content_height(height);
    let t = t.clone();
    area.set_draw_func(move |_, cr, w, h| {
        let (w, h) = (w as f64, h as f64);
        let set = |c: crate::theme::Rgb| {
            cr.set_source_rgb(c.r as f64 / 255.0, c.g as f64 / 255.0, c.b as f64 / 255.0)
        };
        let r = 8.0;
        cr.new_sub_path();
        cr.arc(w - r, r, r, -std::f64::consts::FRAC_PI_2, 0.0);
        cr.arc(w - r, h - r, r, 0.0, std::f64::consts::FRAC_PI_2);
        cr.arc(r, h - r, r, std::f64::consts::FRAC_PI_2, std::f64::consts::PI);
        cr.arc(r, r, r, std::f64::consts::PI, 1.5 * std::f64::consts::PI);
        cr.close_path();
        set(t.background);
        let _ = cr.fill_preserve();
        cr.clip();
        // Fake prompt + output lines.
        let line_h = h / 6.0;
        let bar = |x: f64, y: f64, len: f64, c| {
            set(c);
            cr.rectangle(x, y + line_h * 0.3, len, line_h * 0.45);
            let _ = cr.fill();
        };
        bar(8.0, line_h * 0.6, w * 0.22, t.palette[4]);
        bar(8.0 + w * 0.24, line_h * 0.6, w * 0.18, t.palette[2]);
        bar(8.0, line_h * 1.8, w * 0.55, t.foreground);
        bar(8.0, line_h * 3.0, w * 0.35, t.palette[5]);
        bar(8.0 + w * 0.37, line_h * 3.0, w * 0.25, t.palette[6]);
        bar(8.0, line_h * 4.2, w * 0.12, t.palette[1]);
        set(t.cursor);
        cr.rectangle(8.0 + w * 0.14, line_h * 4.2 + line_h * 0.2, line_h * 0.4, line_h * 0.65);
        let _ = cr.fill();
    });
    area
}

fn theme_gallery(pop: &gtk::Popover) -> gtk::FlowBox {
    let flow = gtk::FlowBox::new();
    flow.set_selection_mode(gtk::SelectionMode::None);
    flow.set_max_children_per_line(3);
    flow.set_min_children_per_line(3);
    flow.set_column_spacing(8);
    flow.set_row_spacing(8);
    flow.set_homogeneous(true);
    let current = state().theme.borrow().name.clone();
    for t in theme::all_themes() {
        let card = gtk::Button::new();
        card.add_css_class("greyb4rt-theme-card");
        if t.name == current {
            card.add_css_class("selected");
        }
        let b = gtk::Box::new(gtk::Orientation::Vertical, 4);
        b.append(&theme_preview(&t, 104, 50));
        let l = gtk::Label::new(Some(&t.name));
        l.add_css_class("caption");
        l.set_ellipsize(gtk::pango::EllipsizeMode::End);
        b.append(&l);
        card.set_child(Some(&b));
        card.set_tooltip_text(Some(&t.name));
        let fl = flow.downgrade();
        let _ = pop;
        card.connect_clicked(move |btn| {
            settings::set_theme(&t);
            // Move the "selected" ring without rebuilding the popover.
            if let Some(fl) = fl.upgrade() {
                let mut c = fl.first_child();
                while let Some(ch) = c {
                    if let Some(btn2) = ch.first_child() {
                        btn2.remove_css_class("selected");
                    }
                    c = ch.next_sibling();
                }
            }
            btn.add_css_class("selected");
        });
        flow.insert(&card, -1);
    }
    flow
}

/// Build the popover content. Called on every open.
pub fn build(win: &Rc<Window>) -> gtk::Popover {
    let pop = gtk::Popover::new();
    pop.add_css_class("greyb4rt-cc");
    pop.set_has_arrow(false);

    let root = gtk::Box::new(gtk::Orientation::Vertical, 10);
    root.set_margin_top(16);
    root.set_margin_bottom(16);
    root.set_margin_start(16);
    root.set_margin_end(16);
    root.set_width_request(380);

    // ── Header: brand + language switch ──
    let head = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let brand = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let title = gtk::Label::new(Some("GR3YB4RT"));
    title.add_css_class("greyb4rt-cc-brand");
    title.set_xalign(0.0);
    let sub = gtk::Label::new(Some(&format!("v{} · {}", env!("CARGO_PKG_VERSION"), state().theme.borrow().name)));
    sub.add_css_class("caption");
    sub.add_css_class("dim-label");
    sub.set_xalign(0.0);
    brand.append(&title);
    brand.append(&sub);
    brand.set_hexpand(true);
    let logo = gtk::Image::new();
    logo.set_pixel_size(40);
    if let Some(t) = crate::logo::texture(&crate::logo::svg(crate::logo::current(), true), 120) {
        logo.set_paintable(Some(&t));
    }
    head.append(&logo);
    head.append(&brand);

    let langs = adw::ToggleGroup::new();
    langs.add_css_class("round");
    for (code, label) in [("en", "EN"), ("es", "ES")] {
        let t = adw::Toggle::new();
        t.set_name(Some(code));
        t.set_label(Some(label));
        langs.add(t);
    }
    langs.set_active_name(Some(lang().code()));
    langs.set_valign(gtk::Align::Center);
    langs.set_tooltip_text(Some(tr("Language")));
    let p = pop.downgrade();
    langs.connect_active_name_notify(move |g| {
        let Some(code) = g.active_name() else { return };
        if Lang::parse(&code) != lang() {
            settings::set_language(Lang::parse(&code));
            if let Some(p) = p.upgrade() {
                p.popdown();
            }
        }
    });
    head.append(&langs);
    root.append(&head);

    // ── Quick actions ──
    root.append(&section_title(tr("Quick actions")));
    let grid = gtk::Grid::new();
    grid.set_column_spacing(8);
    grid.set_row_spacing(8);
    grid.set_column_homogeneous(true);
    let tiles = [
        ("tab-new-symbolic", tr("New tab"), Action::NewTab),
        ("view-dual-symbolic", tr("Split right"), Action::NewSplit(Dir::Right)),
        ("view-continuous-symbolic", tr("Split down"), Action::NewSplit(Dir::Down)),
        ("system-search-symbolic", tr("Search"), Action::Search),
        ("view-fullscreen-symbolic", tr("Fullscreen"), Action::ToggleFullscreen),
        ("window-new-symbolic", tr("New window"), Action::NewWindow),
    ];
    for (i, (icon, label, action)) in tiles.into_iter().enumerate() {
        grid.attach(&tile(icon, label, win, &pop, action), (i % 3) as i32, (i / 3) as i32, 1, 1);
    }
    root.append(&grid);

    // ── Appearance ──
    root.append(&section_title(tr("Appearance")));
    let st = state();
    let card = gtk::Box::new(gtk::Orientation::Vertical, 10);
    card.add_css_class("greyb4rt-cc-card");

    let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let l = gtk::Label::new(Some(tr("Transparency")));
    l.set_hexpand(true);
    l.set_xalign(0.0);
    let sw = gtk::Switch::new();
    sw.set_active(st.opacity.get() < 1.0);
    row.append(&l);
    row.append(&sw);
    card.append(&row);

    let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let l = gtk::Label::new(Some(tr("Opacity")));
    l.set_xalign(0.0);
    let scale = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.30, 1.0, 0.01);
    scale.set_value(st.opacity.get());
    scale.set_hexpand(true);
    scale.set_draw_value(false);
    let pct = gtk::Label::new(Some(&format!("{:.0}%", st.opacity.get() * 100.0)));
    pct.add_css_class("numeric");
    pct.set_width_chars(4);
    row.append(&l);
    row.append(&scale);
    row.append(&pct);
    card.append(&row);

    let pending: Rc<RefCell<Option<glib::SourceId>>> = Rc::default();
    let pct_c = pct.clone();
    let sw_c = sw.clone();
    scale.connect_value_changed(move |s| {
        let v = s.value();
        state().set_opacity(v);
        pct_c.set_text(&format!("{:.0}%", v * 100.0));
        sw_c.set_active(v < 1.0);
        // Persist after the slider settles.
        if let Some(id) = pending.borrow_mut().take() {
            id.remove();
        }
        let pend = pending.clone();
        *pending.borrow_mut() = Some(glib::timeout_add_local_once(Duration::from_millis(400), move || {
            pend.borrow_mut().take();
            settings::persist_opacity(v);
        }));
    });
    let sc = scale.downgrade();
    sw.connect_state_set(move |_, on| {
        let st = state();
        if on != (st.opacity.get() < 1.0) {
            st.toggle_transparency();
            if let Some(sc) = sc.upgrade() {
                sc.set_value(st.opacity.get());
            }
        }
        glib::Propagation::Proceed
    });

    let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let l = gtk::Label::new(Some(tr("Font size")));
    l.set_hexpand(true);
    l.set_xalign(0.0);
    let size = win.current_terminal().map(|t| t.current_font_size()).unwrap_or(st.config.borrow().font_size);
    let size_l = gtk::Label::new(Some(&format!("{size:.0}")));
    size_l.add_css_class("numeric");
    size_l.set_width_chars(3);
    let minus = gtk::Button::with_label("−");
    let plus = gtk::Button::with_label("+");
    for b in [&minus, &plus] {
        b.add_css_class("circular");
        b.add_css_class("flat");
    }
    for (btn, delta) in [(&minus, -1.0), (&plus, 1.0)] {
        let w = Rc::downgrade(win);
        let sl = size_l.clone();
        btn.connect_clicked(move |_| {
            if let Some(t) = w.upgrade().and_then(|w| w.current_terminal()) {
                t.change_font_size(delta);
                sl.set_text(&format!("{:.0}", t.current_font_size()));
            }
        });
    }
    row.append(&l);
    row.append(&minus);
    row.append(&size_l);
    row.append(&plus);
    card.append(&row);
    root.append(&card);

    // ── Themes ──
    root.append(&section_title(tr("Themes")));
    root.append(&theme_gallery(&pop));

    // ── Footer ──
    let footer = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    footer.set_homogeneous(true);
    let mk = |icon: &str, tip: &str, action: Action| {
        let b = gtk::Button::from_icon_name(icon);
        b.set_tooltip_text(Some(tip));
        b.add_css_class("greyb4rt-cc-foot");
        let w = Rc::downgrade(win);
        let p = pop.downgrade();
        b.connect_clicked(move |_| {
            if let Some(p) = p.upgrade() {
                p.popdown();
            }
            if let Some(w) = w.upgrade() {
                let a = action.clone();
                glib::idle_add_local_once(move || w.dispatch(&a));
            }
        });
        b
    };
    footer.append(&mk("applications-engineering-symbolic", tr("DEV panel"), Action::ToggleDevPanel));
    footer.append(&mk("emblem-system-symbolic", tr("Settings"), Action::OpenSettings));
    footer.append(&mk("utilities-terminal-symbolic", tr("Command palette"), Action::CommandPalette));
    footer.append(&mk("document-edit-symbolic", tr("Open config file"), Action::OpenConfig));
    footer.append(&mk("view-refresh-symbolic", tr("Reload config"), Action::ReloadConfig));
    footer.append(&mk("help-about-symbolic", tr("About GR3YB4RT"), Action::About));
    root.append(&footer);

    pop.set_child(Some(&root));
    pop
}
