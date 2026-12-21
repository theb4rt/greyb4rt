//! Inline images: kitty graphics protocol and sixel.
//!
//! The PTY reader thread decodes images into GDK textures (thread-safe) and
//! anchors placements at absolute grid lines (`history_size + line`, the
//! same scheme as prompt marks), so they scroll with the text. The widget
//! draws them over the grid.

pub mod kitty;
pub mod sixel;

use std::collections::HashMap;
use std::sync::Arc;

use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::term::{Term, TermMode};
use gtk::prelude::*;
use gtk::{gdk, glib};

/// Total decoded image memory kept per terminal.
const MAX_BYTES: usize = 320 << 20;
const MAX_PLACEMENTS: usize = 512;

pub struct Image {
    pub texture: gdk::Texture,
    pub width: u32,
    pub height: u32,
}

impl Image {
    fn bytes(&self) -> usize {
        self.width as usize * self.height as usize * 4
    }

    pub fn from_rgba(width: u32, height: u32, rgba: Vec<u8>) -> Option<Self> {
        Self::from_raw(width, height, rgba, gdk::MemoryFormat::R8g8b8a8, 4)
    }

    pub fn from_raw(width: u32, height: u32, data: Vec<u8>, format: gdk::MemoryFormat, bpp: usize) -> Option<Self> {
        let stride = width as usize * bpp;
        if width == 0 || height == 0 || data.len() < stride * height as usize {
            return None;
        }
        let bytes = glib::Bytes::from_owned(data);
        let texture = gdk::MemoryTexture::new(width as i32, height as i32, format, &bytes, stride);
        Some(Self { texture: texture.into(), width, height })
    }

    /// PNG / JPEG / … via GTK's loaders.
    pub fn from_encoded(data: Vec<u8>) -> Option<Self> {
        let texture = gdk::Texture::from_bytes(&glib::Bytes::from_owned(data)).ok()?;
        let (width, height) = (texture.width() as u32, texture.height() as u32);
        Some(Self { texture, width, height })
    }
}

pub struct Placement {
    pub image: Arc<Image>,
    pub image_id: u32,
    pub placement_id: u32,
    /// Absolute line of the top row (`history_size + line`).
    pub abs_line: usize,
    pub col: usize,
    pub rows: usize,
    /// Pixel offset inside the first cell.
    pub offset: (f32, f32),
    /// Source rectangle in image pixels.
    pub src: (f32, f32, f32, f32),
    /// Size on screen, in logical pixels.
    pub size: (f32, f32),
    pub alt_screen: bool,
}

#[derive(Default)]
pub struct Graphics {
    pub images: HashMap<u32, Arc<Image>>,
    pub placements: Vec<Placement>,
    pending: Option<kitty::Pending>,
    next_auto_id: u32,
    /// Cell size in pixels, as reported to apps via TIOCGWINSZ.
    pub cell: (f32, f32),
}

pub struct PlaceRequest {
    pub image: Arc<Image>,
    pub image_id: u32,
    pub placement_id: u32,
    pub src: Option<(u32, u32, u32, u32)>,
    /// Requested size in cells.
    pub cols: u32,
    pub rows: u32,
    pub offset: (u32, u32),
    pub move_cursor: bool,
    /// Sixel puts the cursor below the image; kitty after its last cell.
    pub sixel: bool,
}

impl Graphics {
    pub fn new(cell: (f32, f32)) -> Self {
        Self { cell, ..Default::default() }
    }

    fn auto_id(&mut self) -> u32 {
        self.next_auto_id = self.next_auto_id.wrapping_add(1).max(1);
        (1 << 31) | self.next_auto_id
    }

    /// Place an image at the cursor. Returns the bytes to feed the parser to
    /// move the cursor past it.
    pub fn place<T>(&mut self, term: &Term<T>, req: PlaceRequest) -> Vec<u8> {
        let (cw, ch) = (self.cell.0.max(1.0), self.cell.1.max(1.0));
        let img = &req.image;
        let (sx, sy, sw, sh) = match req.src {
            Some((x, y, w, h)) => {
                let x = x.min(img.width.saturating_sub(1));
                let y = y.min(img.height.saturating_sub(1));
                let w = if w == 0 { img.width - x } else { w.min(img.width - x) };
                let h = if h == 0 { img.height - y } else { h.min(img.height - y) };
                (x as f32, y as f32, w.max(1) as f32, h.max(1) as f32)
            }
            None => (0.0, 0.0, img.width as f32, img.height as f32),
        };
        let size = match (req.cols, req.rows) {
            (0, 0) => (sw, sh),
            (c, 0) => (c as f32 * cw, c as f32 * cw * sh / sw),
            (0, r) => (r as f32 * ch * sw / sh, r as f32 * ch),
            (c, r) => (c as f32 * cw, r as f32 * ch),
        };
        let (ox, oy) = (req.offset.0 as f32, req.offset.1 as f32);
        let cols = ((size.0 + ox) / cw).ceil().max(1.0) as usize;
        let rows = ((size.1 + oy) / ch).ceil().max(1.0) as usize;

        let grid = term.grid();
        let cursor = grid.cursor.point;
        let abs_line = grid.history_size() + cursor.line.0.max(0) as usize;
        let alt_screen = term.mode().contains(TermMode::ALT_SCREEN);
        if req.placement_id != 0 {
            self.placements
                .retain(|p| !(p.image_id == req.image_id && p.placement_id == req.placement_id));
        }
        self.placements.push(Placement {
            image: req.image.clone(),
            image_id: req.image_id,
            placement_id: req.placement_id,
            abs_line,
            col: cursor.column.0,
            rows,
            offset: (ox, oy),
            src: (sx, sy, sw, sh),
            size,
            alt_screen,
        });
        self.evict();

        if !req.move_cursor {
            return Vec::new();
        }
        let mut feed = Vec::new();
        if req.sixel {
            // Below the image, same column (xterm / foot).
            feed.extend(std::iter::repeat_n(b'\n', rows));
        } else {
            feed.extend(std::iter::repeat_n(b'\n', rows - 1));
            feed.extend_from_slice(format!("\x1b[{cols}C").as_bytes());
        }
        feed
    }

    pub fn store(&mut self, id: u32, image: Arc<Image>) {
        self.images.insert(id, image);
        self.evict();
    }

    fn evict(&mut self) {
        while self.placements.len() > MAX_PLACEMENTS {
            self.placements.remove(0);
        }
        loop {
            let mut seen: Vec<*const Image> = Vec::new();
            let mut total = 0;
            for img in self.images.values().chain(self.placements.iter().map(|p| &p.image)) {
                let ptr = Arc::as_ptr(img);
                if !seen.contains(&ptr) {
                    seen.push(ptr);
                    total += img.bytes();
                }
            }
            if total <= MAX_BYTES {
                break;
            }
            // Oldest placement first, then stored images without placements.
            if !self.placements.is_empty() {
                self.placements.remove(0);
            } else if let Some(&id) = self.images.keys().next() {
                self.images.remove(&id);
            } else {
                break;
            }
        }
    }

    pub fn delete_images(&mut self, id: Option<u32>, free: bool) {
        match id {
            Some(id) => {
                self.placements.retain(|p| p.image_id != id);
                if free {
                    self.images.remove(&id);
                }
            }
            None => {
                self.placements.clear();
                if free {
                    self.images.clear();
                }
            }
        }
    }

    /// Screen / scrollback erased.
    pub fn on_clear<T>(&mut self, term: &Term<T>, scrollback: bool) {
        let alt = term.mode().contains(TermMode::ALT_SCREEN);
        if scrollback {
            self.placements.retain(|p| p.alt_screen != alt);
        } else if alt {
            self.placements.retain(|p| !p.alt_screen);
        }
        // On the primary screen ED 2 pushes the text into history; images
        // keep their absolute line and scroll away with it.
    }

    pub fn reset(&mut self) {
        self.placements.clear();
        self.images.clear();
        self.pending = None;
    }
}

/// A placement in viewport coordinates, ready to draw.
pub struct Visible {
    pub texture: gdk::Texture,
    pub tex_size: (f32, f32),
    pub row: i64,
    pub col: usize,
    pub offset: (f32, f32),
    pub src: (f32, f32, f32, f32),
    pub size: (f32, f32),
}

/// Placements intersecting the viewport. Also drops alt-screen images once
/// the alternate screen is gone.
pub fn visible<T>(g: &mut Graphics, term: &Term<T>) -> Vec<Visible> {
    let alt = term.mode().contains(TermMode::ALT_SCREEN);
    if !alt {
        g.placements.retain(|p| !p.alt_screen);
    }
    let grid = term.grid();
    let history = grid.history_size() as i64;
    let offset = grid.display_offset() as i64;
    let lines = grid.screen_lines() as i64;
    g.placements
        .iter()
        .filter(|p| p.alt_screen == alt)
        .filter_map(|p| {
            let row = p.abs_line as i64 - history + offset;
            (row + p.rows as i64 > 0 && row < lines).then(|| Visible {
                texture: p.image.texture.clone(),
                tex_size: (p.image.width as f32, p.image.height as f32),
                row,
                col: p.col,
                offset: p.offset,
                src: p.src,
                size: p.size,
            })
        })
        .collect()
}
