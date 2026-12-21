//! Theme picker dialog with live preview, and theme cycling.

use adw::prelude::*;
use gtk::glib;

use crate::config::Config;
use crate::state::state;
use crate::theme::{self, Theme};

fn persist(name: &str) {
    let quoted = toml::Value::String(name.to_string()).to_string();
    if let Err(e) = Config::persist_value("theme", &quoted) {
        log::warn!("could not save theme: {e:#}");
    } else {
        state().config.borrow_mut().theme = name.to_string();
    }
}

/// Switch to the next/previous theme; returns its name.
pub fn cycle(forward: bool) -> String {
    let themes = theme::all_themes();
    let st = state();
    let current = st.theme.borrow().name.clone();
    let idx = themes.iter().position(|t| t.name == current).unwrap_or(0);
    let n = themes.len();
    let next = if forward { (idx + 1) % n } else { (idx + n - 1) % n };
    let t = themes[next].clone();
    let name = t.name.clone();
    st.set_theme(t);
    persist(&name);
    name
}

fn swatch(theme: &Theme) -> gtk::DrawingArea {
    let area = gtk::DrawingArea::new();
    area.set_content_width(16 * 14);
    area.set_content_height(28);
    area.set_valign(gtk::Align::Center);
    let t = theme.clone();
    area.set_draw_func(move |_, cr, w, h| {
        let set = |c: crate::theme::Rgb| {
            cr.set_source_rgb(c.r as f64 / 255.0, c.g as f64 / 255.0, c.b as f64 / 255.0)
        };
        set(t.background);
        cr.rectangle(0.0, 0.0, w as f64, h as f64);
        let _ = cr.fill();
        let sw = w as f64 / 8.0;
        let hh = h as f64 / 2.0;
        for (i, c) in t.palette.iter().enumerate() {
            set(*c);
            let (x, y) = ((i % 8) as f64 * sw, (i / 8) as f64 * hh);
            cr.rectangle(x + 1.0, y + 1.0, sw - 2.0, hh - 2.0);
            let _ = cr.fill();
        }
    });
    area
}

pub fn show(parent: &impl IsA<gtk::Widget>) {
    let st = state();
    let themes = theme::all_themes();
    let original = st.theme.borrow().clone();

    let list = gtk::ListBox::new();
    list.add_css_class("boxed-list");
    list.set_selection_mode(gtk::SelectionMode::Single);
    for t in &themes {
        let row = adw::ActionRow::builder()
            .title(glib::markup_escape_text(&t.name))
            .subtitle(crate::i18n::trf(
                "background {} · text {}",
                &[&t.background.to_hex(), &t.foreground.to_hex()],
            ))
            .activatable(true)
            .build();
        row.add_suffix(&swatch(t));
        list.append(&row);
        if t.name == original.name {
            list.select_row(Some(&row));
        }
    }

    // Live preview on selection.
    let themes_c = themes.clone();
    list.connect_row_selected(move |_, row| {
        if let Some(row) = row
            && let Some(t) = themes_c.get(row.index() as usize)
        {
            state().set_theme(t.clone());
        }
    });

    let scroller = gtk::ScrolledWindow::new();
    scroller.set_child(Some(&list));
    scroller.set_min_content_height(420);
    scroller.set_propagate_natural_height(true);
    scroller.set_margin_start(12);
    scroller.set_margin_end(12);
    scroller.set_margin_bottom(12);

    let hint = gtk::Label::new(Some(crate::i18n::tr(
        "Custom themes: ~/.config/greybart/themes/*.toml · ctrl+alt+] / ctrl+alt+[ to switch",
    )));
    hint.add_css_class("dim-label");
    hint.add_css_class("caption");
    hint.set_wrap(true);
    hint.set_margin_bottom(12);

    let content = gtk::Box::new(gtk::Orientation::Vertical, 6);
    content.append(&scroller);
    content.append(&hint);

    let header = adw::HeaderBar::new();
    let cancel = gtk::Button::with_label(crate::i18n::tr("Cancel"));
    let apply = gtk::Button::with_label(crate::i18n::tr("Apply"));
    apply.add_css_class("suggested-action");
    header.pack_start(&cancel);
    header.pack_end(&apply);
    header.set_show_end_title_buttons(false);
    header.set_show_start_title_buttons(false);

    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&header);
    toolbar.set_content(Some(&content));

    let dialog = adw::Dialog::builder()
        .title(crate::i18n::tr("Themes"))
        .content_width(520)
        .child(&toolbar)
        .build();

    let applied = std::rc::Rc::new(std::cell::Cell::new(false));
    // Closing without "Aplicar" (Esc, Cancelar) restores the original theme.
    let orig = original.clone();
    let ap = applied.clone();
    dialog.connect_closed(move |_| {
        if !ap.get() && state().theme.borrow().name != orig.name {
            state().set_theme(orig.clone());
        }
    });
    let d = dialog.downgrade();
    cancel.connect_clicked(move |_| {
        if let Some(d) = d.upgrade() {
            d.close();
        }
    });
    let d = dialog.downgrade();
    apply.connect_clicked(move |_| {
        applied.set(true);
        let name = state().theme.borrow().name.clone();
        persist(&name);
        if let Some(d) = d.upgrade() {
            d.close();
        }
    });
    // Activating a row (double-click / Enter) applies too.
    let a = apply.downgrade();
    list.connect_row_activated(move |_, _| {
        if let Some(a) = a.upgrade() {
            a.emit_clicked();
        }
    });

    dialog.present(Some(parent));
}
