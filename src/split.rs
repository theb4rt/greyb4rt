//! Panes and split trees.
//!
//! A tab's content is a `gtk::Box` (the "tab root", CSS class `greyb4rt-tab-root`)
//! holding either one pane or a tree of `gtk::Paned`. A pane is a
//! `gtk::Overlay` (class `greyb4rt-pane`) whose child is a `TerminalWidget` and
//! whose overlay is that terminal's search bar.

use gtk::prelude::*;
use gtk::{glib, graphene};

use crate::keybinds::Dir;
use crate::terminal::{LaunchOptions, SearchUi, TerminalWidget};

pub const ROOT_CLASS: &str = "greyb4rt-tab-root";
pub const PANE_CLASS: &str = "greyb4rt-pane";

/// Create a pane (overlay + terminal + search bar).
pub fn new_pane(launch: LaunchOptions) -> (gtk::Overlay, TerminalWidget) {
    let deco = launch.clone();
    let term = TerminalWidget::new(launch);
    let overlay = gtk::Overlay::new();
    overlay.add_css_class(PANE_CLASS);
    overlay.set_child(Some(&term));
    crate::dev::profiles::decorate_pane(&overlay, &deco);

    let scrollbar = gtk::Scrollbar::new(gtk::Orientation::Vertical, Some(&term.scroll_adjustment()));
    scrollbar.add_css_class("greyb4rt-scrollbar");
    scrollbar.set_halign(gtk::Align::End);
    scrollbar.set_valign(gtk::Align::Fill);
    overlay.add_overlay(&scrollbar);
    term.set_scrollbar(&scrollbar);

    let entry = gtk::SearchEntry::new();
    entry.set_placeholder_text(Some(crate::i18n::tr("Find…")));
    entry.set_width_chars(24);
    let count = gtk::Label::new(None);
    count.add_css_class("match-count");
    let prev = gtk::Button::from_icon_name("go-up-symbolic");
    let next = gtk::Button::from_icon_name("go-down-symbolic");
    let close = gtk::Button::from_icon_name("window-close-symbolic");
    for b in [&prev, &next, &close] {
        b.add_css_class("flat");
    }
    let bar = gtk::Box::new(gtk::Orientation::Horizontal, 2);
    bar.add_css_class("greyb4rt-search");
    bar.append(&entry);
    bar.append(&count);
    bar.append(&prev);
    bar.append(&next);
    bar.append(&close);
    let revealer = gtk::Revealer::new();
    revealer.set_transition_type(gtk::RevealerTransitionType::SlideDown);
    revealer.set_child(Some(&bar));
    revealer.set_halign(gtk::Align::End);
    revealer.set_valign(gtk::Align::Start);
    overlay.add_overlay(&revealer);

    let t = term.downgrade();
    entry.connect_search_changed(move |e| {
        if let Some(t) = t.upgrade() {
            t.set_search_query(&e.text());
        }
    });
    let t = term.downgrade();
    entry.connect_activate(move |_| {
        if let Some(t) = t.upgrade() {
            t.search_next(false);
        }
    });
    let t = term.downgrade();
    entry.connect_stop_search(move |_| {
        if let Some(t) = t.upgrade() {
            t.end_search();
        }
    });
    let t = term.downgrade();
    entry.connect_previous_match(move |_| {
        if let Some(t) = t.upgrade() {
            t.search_next(true);
        }
    });
    let t = term.downgrade();
    entry.connect_next_match(move |_| {
        if let Some(t) = t.upgrade() {
            t.search_next(false);
        }
    });
    let t = term.downgrade();
    prev.connect_clicked(move |_| {
        if let Some(t) = t.upgrade() {
            t.search_next(true);
        }
    });
    let t = term.downgrade();
    next.connect_clicked(move |_| {
        if let Some(t) = t.upgrade() {
            t.search_next(false);
        }
    });
    let t = term.downgrade();
    close.connect_clicked(move |_| {
        if let Some(t) = t.upgrade() {
            t.end_search();
        }
    });
    term.set_search_ui(SearchUi { revealer, entry, count });
    (overlay, term)
}

pub fn new_root(pane: &impl IsA<gtk::Widget>) -> gtk::Box {
    let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
    root.add_css_class(ROOT_CLASS);
    root.set_hexpand(true);
    root.set_vexpand(true);
    root.append(pane);
    root
}

pub fn pane_of(term: &TerminalWidget) -> Option<gtk::Overlay> {
    term.parent()?.downcast().ok()
}

pub fn root_of(w: &impl IsA<gtk::Widget>) -> Option<gtk::Box> {
    let mut cur = w.parent();
    while let Some(c) = cur {
        if c.has_css_class(ROOT_CLASS) {
            return c.downcast().ok();
        }
        cur = c.parent();
    }
    None
}

/// All terminals under a widget, in tree order.
pub fn terminals_in(w: &impl IsA<gtk::Widget>) -> Vec<TerminalWidget> {
    let mut out = Vec::new();
    fn walk(w: &gtk::Widget, out: &mut Vec<TerminalWidget>) {
        if let Some(t) = w.downcast_ref::<TerminalWidget>() {
            out.push(t.clone());
            return;
        }
        let mut c = w.first_child();
        while let Some(ch) = c {
            walk(&ch, out);
            c = ch.next_sibling();
        }
    }
    walk(w.upcast_ref(), &mut out);
    out
}

fn panes_in(w: &gtk::Widget, out: &mut Vec<gtk::Paned>) {
    if let Some(p) = w.downcast_ref::<gtk::Paned>() {
        out.push(p.clone());
    }
    let mut c = w.first_child();
    while let Some(ch) = c {
        panes_in(&ch, out);
        c = ch.next_sibling();
    }
}

/// Swap `old` for `new` inside `parent` (a tab root `Box` or a `Paned`).
fn replace_child(parent: &gtk::Widget, old: &gtk::Widget, new: &gtk::Widget) {
    if let Some(paned) = parent.downcast_ref::<gtk::Paned>() {
        if paned.start_child().as_ref() == Some(old) {
            paned.set_start_child(Some(new));
        } else {
            paned.set_end_child(Some(new));
        }
    } else if let Some(b) = parent.downcast_ref::<gtk::Box>() {
        b.remove(old);
        b.append(new);
    }
}

/// Split the pane holding `term`. Returns the new terminal.
pub fn split(term: &TerminalWidget, dir: Dir, launch: LaunchOptions) -> Option<TerminalWidget> {
    let pane = pane_of(term)?;
    let parent = pane.parent()?;
    unzoom(&root_of(&pane)?);

    let horizontal = matches!(dir, Dir::Left | Dir::Right);
    let size = if horizontal { pane.width() } else { pane.height() };
    let (new_pane, new_term) = new_pane(launch);
    let paned = gtk::Paned::new(if horizontal {
        gtk::Orientation::Horizontal
    } else {
        gtk::Orientation::Vertical
    });
    paned.set_resize_start_child(true);
    paned.set_resize_end_child(true);
    paned.set_shrink_start_child(false);
    paned.set_shrink_end_child(false);
    paned.set_hexpand(true);
    paned.set_vexpand(true);

    let pane_w: gtk::Widget = pane.clone().upcast();
    replace_child(&parent, &pane_w, paned.upcast_ref());
    if matches!(dir, Dir::Right | Dir::Down) {
        paned.set_start_child(Some(&pane));
        paned.set_end_child(Some(&new_pane));
    } else {
        paned.set_start_child(Some(&new_pane));
        paned.set_end_child(Some(&pane));
    }
    if size > 0 {
        paned.set_position(size / 2);
    }
    focus_later(&new_term);
    Some(new_term)
}

fn new_paned(horizontal: bool) -> gtk::Paned {
    let paned = gtk::Paned::new(if horizontal {
        gtk::Orientation::Horizontal
    } else {
        gtk::Orientation::Vertical
    });
    paned.set_resize_start_child(true);
    paned.set_resize_end_child(true);
    paned.set_shrink_start_child(false);
    paned.set_shrink_end_child(false);
    paned.set_hexpand(true);
    paned.set_vexpand(true);
    paned
}

/// Build a split tree from a workspace layout.
pub fn build_layout(
    layout: &crate::dev::store::Layout,
    launch: &dyn Fn(&crate::dev::store::PaneSpec) -> LaunchOptions,
) -> (gtk::Widget, Vec<TerminalWidget>) {
    use crate::dev::store::Layout;
    match layout {
        Layout::Pane(spec) => {
            let (pane, term) = new_pane(launch(spec));
            (pane.upcast(), vec![term])
        }
        Layout::Split { split, ratio, a, b } => {
            let horizontal = !matches!(split.as_str(), "down" | "vertical" | "v");
            let paned = new_paned(horizontal);
            let (wa, mut ta) = build_layout(a, launch);
            let (wb, tb) = build_layout(b, launch);
            paned.set_start_child(Some(&wa));
            paned.set_end_child(Some(&wb));
            ta.extend(tb);
            // Apply the ratio once the paned knows its size.
            let ratio = ratio.clamp(0.1, 0.9);
            let done = std::rc::Rc::new(std::cell::Cell::new(false));
            paned.connect_max_position_notify(move |p| {
                if !done.get() && p.max_position() > 0 {
                    done.set(true);
                    let size = if p.orientation() == gtk::Orientation::Horizontal { p.width() } else { p.height() };
                    p.set_position((size.max(p.max_position()) as f64 * ratio) as i32);
                }
            });
            (paned.upcast(), ta)
        }
    }
}

/// Remove the pane holding `term`. Returns `false` if it was the last pane of
/// its tab (the caller should close the tab).
pub fn close(term: &TerminalWidget) -> bool {
    let Some(pane) = pane_of(term) else { return false };
    let Some(parent) = pane.parent() else { return false };
    let Ok(paned) = parent.clone().downcast::<gtk::Paned>() else {
        return false;
    };
    let Some(grand) = paned.parent() else { return false };
    if let Some(root) = root_of(&pane) {
        unzoom(&root);
    }
    let pane_w: gtk::Widget = pane.upcast();
    let sibling = if paned.start_child().as_ref() == Some(&pane_w) {
        paned.end_child()
    } else {
        paned.start_child()
    };
    let Some(sibling) = sibling else { return false };
    paned.set_start_child(None::<&gtk::Widget>);
    paned.set_end_child(None::<&gtk::Widget>);
    replace_child(&grand, paned.upcast_ref(), &sibling);
    if let Some(t) = terminals_in(&sibling).into_iter().next() {
        focus_later(&t);
    }
    true
}

pub fn focus_later(t: &TerminalWidget) {
    let t = t.downgrade();
    glib::idle_add_local_once(move || {
        if let Some(t) = t.upgrade() {
            t.grab_focus();
        }
    });
}

/// Move focus to the nearest terminal in `dir`.
pub fn goto(term: &TerminalWidget, dir: Dir) {
    let Some(root) = root_of(term) else { return };
    let Some(cur) = term.compute_bounds(&root) else { return };
    let center = |r: &graphene::Rect| (r.x() + r.width() / 2.0, r.y() + r.height() / 2.0);
    let (cx, cy) = center(&cur);
    let mut best: Option<(f32, TerminalWidget)> = None;
    for t in terminals_in(&root) {
        if &t == term || !t.is_visible() {
            continue;
        }
        let Some(b) = t.compute_bounds(&root) else { continue };
        let (tx, ty) = center(&b);
        let (primary, secondary) = match dir {
            Dir::Right if b.x() >= cur.x() + cur.width() - 1.0 => (b.x() - cur.x(), (ty - cy).abs()),
            Dir::Left if b.x() + b.width() <= cur.x() + 1.0 => (cur.x() - b.x(), (ty - cy).abs()),
            Dir::Down if b.y() >= cur.y() + cur.height() - 1.0 => (b.y() - cur.y(), (tx - cx).abs()),
            Dir::Up if b.y() + b.height() <= cur.y() + 1.0 => (cur.y() - b.y(), (tx - cx).abs()),
            _ => continue,
        };
        let score = primary + secondary * 0.5;
        if best.as_ref().is_none_or(|(s, _)| score < *s) {
            best = Some((score, t));
        }
    }
    if let Some((_, t)) = best {
        t.grab_focus();
    }
}

pub fn resize(term: &TerminalWidget, dir: Dir, amount: i32) {
    let want = match dir {
        Dir::Left | Dir::Right => gtk::Orientation::Horizontal,
        Dir::Up | Dir::Down => gtk::Orientation::Vertical,
    };
    let mut cur = term.parent();
    while let Some(w) = cur {
        if w.has_css_class(ROOT_CLASS) {
            return;
        }
        if let Some(p) = w.downcast_ref::<gtk::Paned>()
            && p.orientation() == want
        {
            let delta = if matches!(dir, Dir::Right | Dir::Down) { amount } else { -amount };
            p.set_position((p.position() + delta).max(0));
            return;
        }
        cur = w.parent();
    }
}

pub fn equalize(root: &gtk::Box) {
    let mut panes = Vec::new();
    panes_in(root.upcast_ref(), &mut panes);
    for p in panes {
        let size = if p.orientation() == gtk::Orientation::Horizontal {
            p.width()
        } else {
            p.height()
        };
        p.set_position(size / 2);
    }
}

/// Toggle "zoom": hide every sibling branch along the focused pane's path.
pub fn toggle_zoom(term: &TerminalWidget) {
    let Some(root) = root_of(term) else { return };
    if root.has_css_class("zoomed") {
        unzoom(&root);
        term.grab_focus();
        return;
    }
    let Some(pane) = pane_of(term) else { return };
    let mut child: gtk::Widget = pane.upcast();
    let mut cur = child.parent();
    let mut any = false;
    while let Some(w) = cur {
        if let Some(p) = w.downcast_ref::<gtk::Paned>() {
            let other = if p.start_child().as_ref() == Some(&child) {
                p.end_child()
            } else {
                p.start_child()
            };
            if let Some(o) = other {
                o.set_visible(false);
                any = true;
            }
        }
        if w.has_css_class(ROOT_CLASS) {
            break;
        }
        child = w.clone();
        cur = w.parent();
    }
    if any {
        root.add_css_class("zoomed");
    }
    term.grab_focus();
}

pub fn unzoom(root: &gtk::Box) {
    if !root.has_css_class("zoomed") {
        return;
    }
    root.remove_css_class("zoomed");
    fn show_all(w: &gtk::Widget) {
        w.set_visible(true);
        let mut c = w.first_child();
        while let Some(ch) = c {
            // Don't force-show search revealers' internals; they manage themselves.
            if !ch.is::<gtk::Revealer>() {
                show_all(&ch);
            }
            c = ch.next_sibling();
        }
    }
    show_all(root.upcast_ref());
}
