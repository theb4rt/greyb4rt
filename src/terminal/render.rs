//! Grid renderer: turns the terminal grid into GSK render nodes.
//!
//! Text is shaped with Pango per style run, then every glyph advance is
//! forced onto the cell grid before it becomes a `GskTextNode`, so Nerd Font
//! icons and fallback glyphs can never shift the rest of the line (this is what
//! keeps Powerlevel10k prompts perfectly aligned). Box-drawing, block elements
//! and Powerline separators are drawn as geometry for seamless edges.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::ops::RangeInclusive;

use alacritty_terminal::event::EventListener;
use alacritty_terminal::index::{Column, Line, Point};
use alacritty_terminal::term::Term;
use alacritty_terminal::term::cell::{Cell, Flags};
use alacritty_terminal::term::color::Colors;
use alacritty_terminal::vte::ansi::{Color, CursorShape, NamedColor};
use gtk::prelude::*;
use gtk::{graphene, gsk, pango};
use gsk::prelude::IsRenderNode;

use crate::config::CursorStyle;
use crate::theme::{Rgb, Theme};

pub struct Fonts {
    pub context: pango::Context,
    pub regular: pango::FontDescription,
    pub bold: pango::FontDescription,
    pub italic: pango::FontDescription,
    pub bold_italic: pango::FontDescription,
    pub cell_w: f32,
    pub cell_h: f32,
    pub ascent: f32,
    pub underline_pos: f32,
    pub underline_thickness: f32,
    pub strike_pos: f32,
    /// Bumped on every font change; part of the row-cache key.
    pub generation: u64,
    /// OpenType features ("calt=0,liga=0"); empty = font defaults.
    pub features: String,
}

impl Fonts {
    pub fn new(context: pango::Context, family: &str, size_pt: f64, generation: u64) -> Self {
        let mut regular = pango::FontDescription::new();
        regular.set_family(family);
        regular.set_size((size_pt * pango::SCALE as f64) as i32);
        let mut bold = regular.clone();
        bold.set_weight(pango::Weight::Bold);
        let mut italic = regular.clone();
        italic.set_style(pango::Style::Italic);
        let mut bold_italic = bold.clone();
        bold_italic.set_style(pango::Style::Italic);

        let scale = pango::SCALE as f32;
        let metrics = context.metrics(Some(&regular), None);
        let ascent = metrics.ascent() as f32 / scale;
        let descent = metrics.descent() as f32 / scale;

        // Measure the real advance of a glyph rather than trusting metrics.
        let mut cell_w = metrics.approximate_char_width() as f32 / scale;
        let attrs = pango::AttrList::new();
        attrs.insert(pango::AttrFontDesc::new(&regular));
        if let Some(item) = pango::itemize(&context, "M", 0, 1, &attrs, None).first() {
            let mut glyphs = pango::GlyphString::new();
            pango::shape("M", item.analysis(), &mut glyphs);
            if glyphs.num_glyphs() > 0 {
                cell_w = glyphs.width() as f32 / scale;
            }
        }

        let cell_w = cell_w.round().max(1.0);
        let cell_h = (ascent + descent).ceil().max(1.0);
        let ascent = ascent.round();
        Self {
            context,
            regular,
            bold,
            italic,
            bold_italic,
            cell_w,
            cell_h,
            ascent,
            underline_pos: ascent - metrics.underline_position() as f32 / scale,
            underline_thickness: (metrics.underline_thickness() as f32 / scale).max(1.0),
            strike_pos: ascent - metrics.strikethrough_position() as f32 / scale,
            generation,
            features: String::new(),
        }
    }

    fn desc(&self, bold: bool, italic: bool) -> &pango::FontDescription {
        match (bold, italic) {
            (false, false) => &self.regular,
            (true, false) => &self.bold,
            (false, true) => &self.italic,
            (true, true) => &self.bold_italic,
        }
    }
}

/// Cached, already-positioned text nodes per row content.
#[derive(Default)]
pub struct RowCache {
    rows: HashMap<u64, Vec<gsk::RenderNode>>,
}

impl RowCache {
    pub fn clear(&mut self) {
        self.rows.clear();
    }
}

pub struct RenderParams<'a> {
    pub theme: &'a Theme,
    pub fonts: &'a Fonts,
    pub opacity: f32,
    pub focused: bool,
    pub cursor_blink_on: bool,
    pub cursor_style: CursorStyle,
    pub pad_x: f32,
    pub pad_y: f32,
    pub bold_is_bright: bool,
    pub search_matches: &'a [RangeInclusive<Point>],
    pub focused_match: Option<&'a RangeInclusive<Point>>,
    /// Hovered hyperlink: (viewport row, first col, last col).
    pub hover_link: Option<(usize, usize, usize)>,
    /// Overlay alpha applied when this pane is an unfocused split.
    pub unfocused_fill: Option<f32>,
}

fn rect(x: f32, y: f32, w: f32, h: f32) -> graphene::Rect {
    graphene::Rect::new(x, y, w, h)
}

fn resolve(color: Color, colors: &Colors, theme: &Theme) -> Rgb {
    let over = |i: usize| colors[i].map(|c| Rgb::new(c.r, c.g, c.b));
    match color {
        Color::Spec(c) => Rgb::new(c.r, c.g, c.b),
        Color::Indexed(i) => over(i as usize).unwrap_or_else(|| theme.indexed(i)),
        Color::Named(n) => {
            let idx = n as usize;
            match n {
                NamedColor::Foreground | NamedColor::BrightForeground => {
                    over(idx).unwrap_or(theme.foreground)
                }
                NamedColor::Background => over(idx).unwrap_or(theme.background),
                NamedColor::Cursor => over(idx).unwrap_or(theme.cursor),
                NamedColor::DimForeground => over(idx).unwrap_or(theme.foreground.dim()),
                _ if idx < 16 => over(idx).unwrap_or(theme.palette[idx]),
                _ => {
                    // Dim variants: Dim* map to base 0..8.
                    let base = idx.saturating_sub(NamedColor::DimBlack as usize) % 8;
                    over(idx).unwrap_or(theme.palette[base].dim())
                }
            }
        }
    }
}

/// Fully resolved per-cell style.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Style {
    fg: Rgb,
    bg: Option<Rgb>,
    bold: bool,
    italic: bool,
}

struct RowCell<'a> {
    col: usize,
    cell: &'a Cell,
    style: Style,
    width: usize,
}

fn in_match(m: &RangeInclusive<Point>, p: Point) -> bool {
    m.contains(&p)
}

/// Characters drawn as geometry instead of font glyphs.
fn is_custom_glyph(c: char) -> bool {
    matches!(c,
        '\u{2500}'..='\u{2503}' | '\u{250c}' | '\u{2510}' | '\u{2514}' | '\u{2518}'
        | '\u{251c}' | '\u{2524}' | '\u{252c}' | '\u{2534}' | '\u{253c}'
        | '\u{2580}'..='\u{2590}' | '\u{2591}'..='\u{2593}'
        | '\u{e0b0}' | '\u{e0b2}' | '\u{e0b1}' | '\u{e0b3}')
}

pub fn render<L: EventListener>(
    snapshot: &gtk::Snapshot,
    width: f32,
    height: f32,
    term: &Term<L>,
    p: &RenderParams,
    cache: &mut RowCache,
) {
    let theme = p.theme;
    let fonts = p.fonts;
    let (cw, ch) = (fonts.cell_w, fonts.cell_h);

    // Window background (the only translucent layer).
    snapshot.append_color(&theme.background.to_rgba(p.opacity), &rect(0.0, 0.0, width, height));

    let content = term.renderable_content();
    let colors = content.colors;
    let display_offset = content.display_offset as i32;
    let selection = content.selection;
    let cursor = content.cursor;
    let columns = term.columns_count();
    let screen_lines = term.screen_lines_count();

    // Gather cells per viewport row.
    let mut rows: Vec<Vec<RowCell>> = (0..screen_lines).map(|_| Vec::with_capacity(columns)).collect();
    for indexed in content.display_iter {
        let row = (indexed.point.line.0 + display_offset) as usize;
        if row >= screen_lines {
            continue;
        }
        let cell = indexed.cell;
        let flags = cell.flags;
        let mut fg = resolve(cell.fg, colors, theme);
        let bold = flags.contains(Flags::BOLD);

        if bold {
            if let (Color::Named(NamedColor::Foreground), Some(b)) = (cell.fg, theme.bold) {
                fg = b;
            } else if p.bold_is_bright {
                let bright = match cell.fg {
                    Color::Named(n) if (n as usize) < 8 => Some(Color::Named(n)),
                    Color::Indexed(i) if i < 8 => Some(Color::Indexed(i)),
                    _ => None,
                };
                if let Some(Color::Named(n)) = bright {
                    fg = resolve(Color::Indexed(n as u8 + 8), colors, theme);
                } else if let Some(Color::Indexed(i)) = bright {
                    fg = resolve(Color::Indexed(i + 8), colors, theme);
                }
            }
        }
        if flags.contains(Flags::DIM) {
            fg = fg.dim();
        }

        let mut bg = match cell.bg {
            Color::Named(NamedColor::Background) => None,
            c => Some(resolve(c, colors, theme)),
        };
        if flags.contains(Flags::INVERSE) {
            let real_bg = bg.unwrap_or(theme.background);
            bg = Some(fg);
            fg = real_bg;
        }
        if flags.contains(Flags::HIDDEN) {
            fg = bg.unwrap_or(theme.background);
        }

        let point = indexed.point;
        if p.focused_match.is_some_and(|m| in_match(m, point)) {
            bg = Some(theme.search_selected_background);
            fg = theme.search_selected_foreground;
        } else if p.search_matches.iter().any(|m| in_match(m, point)) {
            bg = Some(theme.search_background);
            fg = theme.search_foreground;
        }
        if selection.as_ref().is_some_and(|s| s.contains(point)) {
            bg = Some(theme.selection_background);
            if let Some(sf) = theme.selection_foreground {
                fg = sf;
            }
        }

        let width = if flags.contains(Flags::WIDE_CHAR) { 2 } else { 1 };
        rows[row].push(RowCell {
            col: point.column.0,
            cell,
            style: Style { fg, bg, bold, italic: flags.contains(Flags::ITALIC) },
            width,
        });
    }

    let mut new_cache: HashMap<u64, Vec<gsk::RenderNode>> = HashMap::with_capacity(screen_lines);

    for (row, cells) in rows.iter().enumerate() {
        let y = p.pad_y + row as f32 * ch;

        // 1. Backgrounds, merged into runs.
        let mut run: Option<(usize, usize, Rgb)> = None;
        let flush = |run: &mut Option<(usize, usize, Rgb)>| {
            if let Some((start, end, c)) = run.take() {
                snapshot.append_color(
                    &c.to_rgba(1.0),
                    &rect(p.pad_x + start as f32 * cw, y, (end - start) as f32 * cw, ch),
                );
            }
        };
        for rc in cells {
            if rc.cell.flags.contains(Flags::WIDE_CHAR_SPACER) {
                continue;
            }
            match (rc.style.bg, &mut run) {
                (Some(c), Some((_, end, rc_c))) if *rc_c == c && *end == rc.col => {
                    *end = rc.col + rc.width;
                }
                (Some(c), _) => {
                    flush(&mut run);
                    run = Some((rc.col, rc.col + rc.width, c));
                }
                (None, _) => flush(&mut run),
            }
        }
        flush(&mut run);

        // 2. Text (cached per row content).
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        fonts.generation.hash(&mut hasher);
        for rc in cells {
            rc.cell.c.hash(&mut hasher);
            if let Some(zw) = rc.cell.zerowidth() {
                zw.hash(&mut hasher);
            }
            rc.style.fg.hash(&mut hasher);
            rc.style.bold.hash(&mut hasher);
            rc.style.italic.hash(&mut hasher);
            rc.col.hash(&mut hasher);
        }
        let key = hasher.finish();
        let nodes = match cache.rows.remove(&key).or_else(|| new_cache.get(&key).cloned()) {
            Some(n) => n,
            None => shape_row(fonts, cells),
        };
        if !nodes.is_empty() {
            snapshot.save();
            snapshot.translate(&graphene::Point::new(p.pad_x, y));
            for n in &nodes {
                snapshot.append_node(n);
            }
            snapshot.restore();
        }
        new_cache.insert(key, nodes);

        // 3. Custom glyphs and decorations.
        for rc in cells {
            let x = p.pad_x + rc.col as f32 * cw;
            let c = rc.cell.c;
            if is_custom_glyph(c) {
                draw_custom_glyph(snapshot, c, x, y, cw, ch, rc.style.fg, rc.style.bg, theme);
            }
            let flags = rc.cell.flags;
            let color = rc.style.fg.to_rgba(1.0);
            let w = rc.width as f32 * cw;
            let ut = fonts.underline_thickness;
            if flags.intersects(Flags::ALL_UNDERLINES) {
                let uy = y + fonts.underline_pos.min(ch - ut);
                if flags.contains(Flags::DOUBLE_UNDERLINE) {
                    snapshot.append_color(&color, &rect(x, uy, w, ut));
                    snapshot.append_color(&color, &rect(x, (uy - 2.0 * ut).max(y), w, ut));
                } else if flags.contains(Flags::UNDERCURL)
                    || flags.contains(Flags::DOTTED_UNDERLINE)
                    || flags.contains(Flags::DASHED_UNDERLINE)
                {
                    let seg = (cw / 4.0).max(1.0);
                    let mut sx = x;
                    let mut on = true;
                    while sx < x + w {
                        if on {
                            snapshot.append_color(&color, &rect(sx, uy, seg.min(x + w - sx), ut));
                        }
                        on = !on;
                        sx += seg;
                    }
                } else {
                    snapshot.append_color(&color, &rect(x, uy, w, ut));
                }
            }
            if flags.contains(Flags::STRIKEOUT) {
                snapshot.append_color(&color, &rect(x, y + fonts.strike_pos, w, ut));
            }
        }

        if let Some((lrow, c0, c1)) = p.hover_link
            && lrow == row
        {
            let x = p.pad_x + c0 as f32 * cw;
            snapshot.append_color(
                &theme.accent.to_rgba(1.0),
                &rect(x, y + fonts.underline_pos.min(ch - 1.0), (c1 + 1 - c0) as f32 * cw, 1.0),
            );
        }
    }
    cache.rows = new_cache;

    // 4. Cursor.
    let cursor_row = cursor.point.line.0 + display_offset;
    if cursor.shape != CursorShape::Hidden && cursor_row >= 0 && (cursor_row as usize) < screen_lines {
        let row = cursor_row as usize;
        let col = cursor.point.column.0;
        let x = p.pad_x + col as f32 * cw;
        let y = p.pad_y + row as f32 * ch;
        let cell = rows[row].iter().find(|rc| rc.col == col);
        let wide = cell.is_some_and(|rc| rc.width == 2);
        let w = if wide { 2.0 * cw } else { cw };
        let color = theme.cursor.to_rgba(1.0);

        let shape = match (cursor.shape, p.cursor_style) {
            (CursorShape::Block, CursorStyle::Bar) => CursorShape::Beam,
            (CursorShape::Block, CursorStyle::Underline) => CursorShape::Underline,
            (s, _) => s,
        };
        if !p.focused {
            let t = 1.0;
            snapshot.append_color(&color, &rect(x, y, w, t));
            snapshot.append_color(&color, &rect(x, y + ch - t, w, t));
            snapshot.append_color(&color, &rect(x, y, t, ch));
            snapshot.append_color(&color, &rect(x + w - t, y, t, ch));
        } else if p.cursor_blink_on {
            match shape {
                CursorShape::Beam => snapshot.append_color(&color, &rect(x, y, 2.0, ch)),
                CursorShape::Underline => {
                    snapshot.append_color(&color, &rect(x, y + ch - 2.0, w, 2.0))
                }
                CursorShape::HollowBlock => {
                    snapshot.append_color(&color, &rect(x, y, w, 1.0));
                    snapshot.append_color(&color, &rect(x, y + ch - 1.0, w, 1.0));
                    snapshot.append_color(&color, &rect(x, y, 1.0, ch));
                    snapshot.append_color(&color, &rect(x + w - 1.0, y, 1.0, ch));
                }
                _ => {
                    snapshot.append_color(&color, &rect(x, y, w, ch));
                    if let Some(rc) = cell
                        && rc.cell.c != ' '
                    {
                        let mut style = rc.style;
                        style.fg = theme.cursor_text;
                        let one = [RowCell { col: 0, cell: rc.cell, style, width: rc.width }];
                        if is_custom_glyph(rc.cell.c) {
                            draw_custom_glyph(
                                snapshot, rc.cell.c, x, y, cw, ch, style.fg, None, theme,
                            );
                        } else {
                            snapshot.save();
                            snapshot.translate(&graphene::Point::new(x, y));
                            for n in shape_row(fonts, &one) {
                                snapshot.append_node(&n);
                            }
                            snapshot.restore();
                        }
                    }
                }
            }
        }
    }

    if let Some(alpha) = p.unfocused_fill {
        snapshot.append_color(&theme.background.to_rgba(alpha), &rect(0.0, 0.0, width, height));
    }
}

/// Shape one row into positioned text nodes (relative to the row origin).
fn shape_row(fonts: &Fonts, cells: &[RowCell]) -> Vec<gsk::RenderNode> {
    let mut nodes = Vec::new();
    let mut i = 0;
    while i < cells.len() {
        let rc = &cells[i];
        let skip = rc.cell.c == ' '
            || rc.cell.c == '\t'
            || rc.cell.flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
            || rc.cell.flags.contains(Flags::HIDDEN)
            || is_custom_glyph(rc.cell.c);
        if skip {
            i += 1;
            continue;
        }
        // Extend the run while style matches.
        let style = rc.style;
        let mut j = i;
        let mut text = String::new();
        // (byte offset in text, column, width in cells)
        let mut map: Vec<(usize, usize, usize)> = Vec::new();
        while j < cells.len() {
            let c = &cells[j];
            if c.cell.flags.contains(Flags::WIDE_CHAR_SPACER) {
                j += 1;
                continue;
            }
            let breaks = c.style.fg != style.fg
                || c.style.bold != style.bold
                || c.style.italic != style.italic
                || c.cell.flags.contains(Flags::HIDDEN)
                || is_custom_glyph(c.cell.c)
                || c.cell.flags.contains(Flags::LEADING_WIDE_CHAR_SPACER);
            if breaks {
                break;
            }
            map.push((text.len(), c.col, c.width));
            text.push(c.cell.c);
            if let Some(zw) = c.cell.zerowidth() {
                text.extend(zw.iter());
            }
            j += 1;
        }
        if j == i {
            i += 1;
            continue;
        }
        shape_run(fonts, &text, &map, style, &mut nodes);
        i = j;
    }
    nodes
}

fn shape_run(
    fonts: &Fonts,
    text: &str,
    map: &[(usize, usize, usize)],
    style: Style,
    out: &mut Vec<gsk::RenderNode>,
) {
    if text.trim().is_empty() {
        return;
    }
    let scale = pango::SCALE as f32;
    let cw = fonts.cell_w;
    let color = style.fg.to_rgba(1.0);
    let attrs = pango::AttrList::new();
    attrs.insert(pango::AttrFontDesc::new(fonts.desc(style.bold, style.italic)));
    if !fonts.features.is_empty() {
        attrs.insert(pango::AttrFontFeatures::new(&fonts.features));
    }

    // Column at a byte offset (the cell containing that byte).
    let col_at = |byte: usize| -> usize {
        let idx = match map.binary_search_by_key(&byte, |m| m.0) {
            Ok(i) => i,
            Err(i) => i.saturating_sub(1),
        };
        map[idx].1
    };
    let end_col = map.last().map(|m| m.1 + m.2).unwrap_or(0);

    let items = pango::itemize(&fonts.context, text, 0, text.len() as i32, &attrs, None);
    for item in &items {
        let off = item.offset() as usize;
        let len = item.length() as usize;
        let item_text = &text[off..off + len];
        let mut glyphs = pango::GlyphString::new();
        pango::shape(item_text, item.analysis(), &mut glyphs);
        let n = glyphs.num_glyphs() as usize;
        if n == 0 {
            continue;
        }
        let clusters: Vec<usize> = glyphs.log_clusters().iter().map(|&c| off + c as usize).collect();
        let item_start_col = col_at(off);

        // Distinct clusters in visual order with their target columns.
        let infos = glyphs.glyph_info_mut();
        let mut g = 0;
        while g < n {
            let cl = clusters[g];
            let mut h = g;
            while h + 1 < n && clusters[h + 1] == cl {
                h += 1;
            }
            let start_col = col_at(cl);
            let next_col = if h + 1 < n { col_at(clusters[h + 1]) } else {
                // End of item: the column after the item's last cell.
                let last_byte = off + len;
                if last_byte >= text.len() { end_col } else { col_at(last_byte) }
            };
            let span = next_col.saturating_sub(start_col).max(1) as f32 * cw;
            // Keep relative widths inside the cluster; last glyph absorbs the rest.
            let mut used = 0i32;
            for k in g..h {
                used += infos[k].geometry().width();
            }
            let target = (span * scale) as i32 - used;
            infos[h].geometry_mut().set_width(target);
            g = h + 1;
        }

        let font = item.analysis().font();
        if let Some(node) = gsk::TextNode::new(
            &font,
            &glyphs,
            &color,
            &graphene::Point::new(item_start_col as f32 * cw, fonts.ascent),
        ) {
            out.push(node.upcast());
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_custom_glyph(
    snapshot: &gtk::Snapshot,
    c: char,
    x: f32,
    y: f32,
    cw: f32,
    ch: f32,
    fg: Rgb,
    _bg: Option<Rgb>,
    _theme: &Theme,
) {
    let color = fg.to_rgba(1.0);
    let light = (cw / 8.0).round().max(1.0);
    let heavy = (light * 2.0).max(2.0);
    let cx = x + ((cw - light) / 2.0).floor();
    let cy = y + ((ch - light) / 2.0).floor();
    let hline = |t: f32, x0: f32, x1: f32| {
        let yy = y + ((ch - t) / 2.0).floor();
        snapshot.append_color(&color, &rect(x0, yy, x1 - x0, t));
    };
    let vline = |t: f32, y0: f32, y1: f32| {
        let xx = x + ((cw - t) / 2.0).floor();
        snapshot.append_color(&color, &rect(xx, y0, t, y1 - y0));
    };
    let (l, r, t, b) = (x, x + cw, y, y + ch);
    let mid_x = cx + light;
    let mid_y = cy + light;
    match c {
        '\u{2500}' => hline(light, l, r),
        '\u{2501}' => hline(heavy, l, r),
        '\u{2502}' => vline(light, t, b),
        '\u{2503}' => vline(heavy, t, b),
        '\u{250c}' => { hline(light, cx, r); vline(light, cy, b); }
        '\u{2510}' => { hline(light, l, mid_x); vline(light, cy, b); }
        '\u{2514}' => { hline(light, cx, r); vline(light, t, mid_y); }
        '\u{2518}' => { hline(light, l, mid_x); vline(light, t, mid_y); }
        '\u{251c}' => { vline(light, t, b); hline(light, cx, r); }
        '\u{2524}' => { vline(light, t, b); hline(light, l, mid_x); }
        '\u{252c}' => { hline(light, l, r); vline(light, cy, b); }
        '\u{2534}' => { hline(light, l, r); vline(light, t, mid_y); }
        '\u{253c}' => { hline(light, l, r); vline(light, t, b); }
        // Block elements.
        '\u{2580}' => snapshot.append_color(&color, &rect(x, y, cw, (ch / 2.0).round())),
        '\u{2581}'..='\u{2588}' => {
            let eighths = (c as u32 - 0x2580) as f32;
            let h = (ch * eighths / 8.0).round();
            snapshot.append_color(&color, &rect(x, y + ch - h, cw, h));
        }
        '\u{2589}'..='\u{258f}' => {
            let eighths = (0x2590 - c as u32) as f32;
            snapshot.append_color(&color, &rect(x, y, (cw * eighths / 8.0).round(), ch));
        }
        '\u{2590}' => {
            let half = (cw / 2.0).round();
            snapshot.append_color(&color, &rect(x + half, y, cw - half, ch));
        }
        '\u{2591}'..='\u{2593}' => {
            let alpha = [0.25, 0.5, 0.75][(c as u32 - 0x2591) as usize];
            snapshot.append_color(&fg.to_rgba(alpha), &rect(x, y, cw, ch));
        }
        // Powerline separators.
        '\u{e0b0}' | '\u{e0b2}' => {
            let pb = gsk::PathBuilder::new();
            if c == '\u{e0b0}' {
                pb.move_to(l, t);
                pb.line_to(r, t + ch / 2.0);
                pb.line_to(l, b);
            } else {
                pb.move_to(r, t);
                pb.line_to(l, t + ch / 2.0);
                pb.line_to(r, b);
            }
            pb.close();
            snapshot.append_fill(&pb.to_path(), gsk::FillRule::Winding, &color);
        }
        '\u{e0b1}' | '\u{e0b3}' => {
            let pb = gsk::PathBuilder::new();
            if c == '\u{e0b1}' {
                pb.move_to(l, t);
                pb.line_to(r, t + ch / 2.0);
                pb.line_to(l, b);
            } else {
                pb.move_to(r, t);
                pb.line_to(l, t + ch / 2.0);
                pb.line_to(r, b);
            }
            let stroke = gsk::Stroke::new(light);
            snapshot.append_stroke(&pb.to_path(), &stroke, &color);
        }
        _ => {}
    }
}

/// Helper traits so the renderer does not depend on `Dimensions` imports at call sites.
trait TermDims {
    fn columns_count(&self) -> usize;
    fn screen_lines_count(&self) -> usize;
}

impl<L> TermDims for Term<L> {
    fn columns_count(&self) -> usize {
        use alacritty_terminal::grid::Dimensions;
        self.columns()
    }
    fn screen_lines_count(&self) -> usize {
        use alacritty_terminal::grid::Dimensions;
        self.screen_lines()
    }
}

/// Convert pixel coordinates (widget-relative) to a viewport cell.
pub fn pixel_to_cell(
    fonts: &Fonts,
    pad: (f32, f32),
    x: f64,
    y: f64,
    columns: usize,
    lines: usize,
) -> (usize, usize, bool) {
    let fx = ((x as f32 - pad.0) / fonts.cell_w).max(0.0);
    let col = (fx as usize).min(columns.saturating_sub(1));
    let right_half = fx.fract() >= 0.5;
    let row = (((y as f32 - pad.1) / fonts.cell_h).max(0.0) as usize).min(lines.saturating_sub(1));
    (col, row, right_half)
}

/// Viewport row → grid point.
pub fn viewport_to_point(row: usize, col: usize, display_offset: usize) -> Point {
    Point::new(Line(row as i32 - display_offset as i32), Column(col))
}
