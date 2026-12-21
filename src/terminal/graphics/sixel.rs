//! Sixel decoder (DEC VT340 / xterm style) → RGBA pixels.

const MAX_SIDE: usize = 8192;

/// VT340 default palette, in percent.
const VT340: [(u8, u8, u8); 16] = [
    (0, 0, 0),
    (20, 20, 80),
    (80, 13, 13),
    (20, 80, 20),
    (80, 20, 80),
    (20, 80, 80),
    (80, 80, 20),
    (53, 53, 53),
    (26, 26, 26),
    (33, 33, 60),
    (60, 26, 26),
    (33, 60, 33),
    (60, 33, 60),
    (33, 60, 60),
    (60, 60, 33),
    (80, 80, 80),
];

fn pct(v: u32) -> u8 {
    ((v.min(100) * 255 + 50) / 100) as u8
}

fn rgba(r: u8, g: u8, b: u8) -> u32 {
    u32::from_le_bytes([r, g, b, 255])
}

/// DEC HLS (hue 0 = blue) → RGB.
fn hls(h: u32, l: u32, s: u32) -> u32 {
    let h = ((h as f32 - 120.0).rem_euclid(360.0)) / 360.0;
    let (l, s) = (l.min(100) as f32 / 100.0, s.min(100) as f32 / 100.0);
    if s == 0.0 {
        let v = (l * 255.0).round() as u8;
        return rgba(v, v, v);
    }
    let q = if l < 0.5 { l * (1.0 + s) } else { l + s - l * s };
    let p = 2.0 * l - q;
    let f = |mut t: f32| {
        t = t.rem_euclid(1.0);
        let v = if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        };
        (v * 255.0).round() as u8
    };
    rgba(f(h + 1.0 / 3.0), f(h), f(h - 1.0 / 3.0))
}

struct Canvas {
    w: usize,
    h: usize,
    px: Vec<u32>,
}

impl Canvas {
    fn ensure(&mut self, w: usize, h: usize) -> bool {
        if w > MAX_SIDE || h > MAX_SIDE {
            return false;
        }
        if w <= self.w && h <= self.h {
            return true;
        }
        let (nw, nh) = (w.max(self.w).next_power_of_two().min(MAX_SIDE), h.max(self.h).max(6).next_power_of_two().min(MAX_SIDE));
        let mut px = vec![0u32; nw * nh];
        for y in 0..self.h {
            px[y * nw..y * nw + self.w].copy_from_slice(&self.px[y * self.w..(y + 1) * self.w]);
        }
        *self = Canvas { w: nw, h: nh, px };
        true
    }
}

pub struct Decoded {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

fn numbers(data: &[u8], mut i: usize, max: usize) -> (Vec<u32>, usize) {
    let mut out = Vec::new();
    let mut cur: Option<u32> = None;
    while i < data.len() {
        match data[i] {
            b @ b'0'..=b'9' => cur = Some(cur.unwrap_or(0).saturating_mul(10).saturating_add((b - b'0') as u32)),
            b';' => {
                out.push(cur.take().unwrap_or(0));
                if out.len() >= max {
                    return (out, i + 1);
                }
            }
            _ => break,
        }
        i += 1;
    }
    if let Some(c) = cur {
        out.push(c);
    }
    (out, i)
}

/// Decode a sixel body. `params` are the DCS parameters (P1;P2;P3).
pub fn decode(params: &[u8], data: &[u8]) -> Option<Decoded> {
    let _p2 = std::str::from_utf8(params).ok().and_then(|s| s.split(';').nth(1)).and_then(|v| v.parse::<u32>().ok());
    let mut palette = vec![rgba(0, 0, 0); 1024];
    for (i, &(r, g, b)) in VT340.iter().enumerate() {
        palette[i] = rgba(pct(r as u32), pct(g as u32), pct(b as u32));
    }
    let mut canvas = Canvas { w: 0, h: 0, px: Vec::new() };
    let (mut x, mut y, mut color) = (0usize, 0usize, 0usize);
    let (mut max_x, mut max_y) = (0usize, 0usize);
    let (mut raster_w, mut raster_h) = (0usize, 0usize);

    let paint = |canvas: &mut Canvas, x: usize, y: usize, bits: u8, n: usize, c: u32, max_x: &mut usize, max_y: &mut usize| -> bool {
        if bits == 0 {
            *max_x = (*max_x).max(x + n);
            return true;
        }
        if !canvas.ensure(x + n, y + 6) {
            return false;
        }
        for bit in 0..6 {
            if bits & (1 << bit) != 0 {
                let row = (y + bit) * canvas.w;
                canvas.px[row + x..row + x + n].fill(c);
                *max_y = (*max_y).max(y + bit + 1);
            }
        }
        *max_x = (*max_x).max(x + n);
        true
    };

    let mut i = 0;
    while i < data.len() {
        let b = data[i];
        match b {
            b'"' => {
                let (n, next) = numbers(data, i + 1, 4);
                if n.len() >= 4 && n[2] > 0 && n[3] > 0 {
                    raster_w = (n[2] as usize).min(MAX_SIDE);
                    raster_h = (n[3] as usize).min(MAX_SIDE);
                    canvas.ensure(raster_w, raster_h);
                }
                i = next;
                continue;
            }
            b'#' => {
                let (n, next) = numbers(data, i + 1, 5);
                if let Some(&pc) = n.first() {
                    color = (pc as usize).min(1023);
                    if n.len() >= 5 {
                        palette[color] = match n[1] {
                            1 => hls(n[2], n[3], n[4]),
                            _ => rgba(pct(n[2]), pct(n[3]), pct(n[4])),
                        };
                    }
                }
                i = next;
                continue;
            }
            b'!' => {
                let (n, next) = numbers(data, i + 1, 1);
                let count = (n.first().copied().unwrap_or(1).max(1) as usize).min(MAX_SIDE);
                if let Some(&c) = data.get(next)
                    && (0x3f..=0x7e).contains(&c)
                {
                    if !paint(&mut canvas, x, y, c - 0x3f, count, palette[color], &mut max_x, &mut max_y) {
                        return None;
                    }
                    x += count;
                    i = next + 1;
                } else {
                    i = next;
                }
                continue;
            }
            b'$' => x = 0,
            b'-' => {
                x = 0;
                y += 6;
            }
            0x3f..=0x7e => {
                if !paint(&mut canvas, x, y, b - 0x3f, 1, palette[color], &mut max_x, &mut max_y) {
                    return None;
                }
                x += 1;
            }
            _ => {}
        }
        i += 1;
    }

    let (w, h) = (max_x.max(raster_w), max_y.max(raster_h));
    if w == 0 || h == 0 {
        return None;
    }
    canvas.ensure(w, h);
    let mut rgba_out = Vec::with_capacity(w * h * 4);
    for row in 0..h {
        for col in 0..w {
            rgba_out.extend_from_slice(&canvas.px[row * canvas.w + col].to_le_bytes());
        }
    }
    Some(Decoded { width: w as u32, height: h as u32, rgba: rgba_out })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn px(d: &Decoded, x: usize, y: usize) -> [u8; 4] {
        let i = (y * d.width as usize + x) * 4;
        d.rgba[i..i + 4].try_into().unwrap()
    }

    #[test]
    fn decodes_bands_colors_and_repeats() {
        // 2-band image: red 4x6 block, then a green 2x1 line on the next band.
        let body = b"\"1;1;4;12#1;2;100;0;0#2;2;0;100;0#1!4~-#2@@$";
        let d = decode(b"0;1;0", body).unwrap();
        assert_eq!((d.width, d.height), (4, 12));
        assert_eq!(px(&d, 0, 0), [255, 0, 0, 255]);
        assert_eq!(px(&d, 3, 5), [255, 0, 0, 255]);
        assert_eq!(px(&d, 1, 6), [0, 255, 0, 255]);
        assert_eq!(px(&d, 2, 6), [0, 0, 0, 0]); // untouched → transparent
        assert_eq!(px(&d, 0, 7), [0, 0, 0, 0]);
    }

    #[test]
    fn hls_colors() {
        // DEC hue 120 is red, 240 is green, 0 is blue.
        assert_eq!(hls(120, 50, 100).to_le_bytes(), [255, 0, 0, 255]);
        assert_eq!(hls(240, 50, 100).to_le_bytes(), [0, 255, 0, 255]);
        assert_eq!(hls(0, 50, 100).to_le_bytes(), [0, 0, 255, 255]);
    }

    #[test]
    fn rejects_huge() {
        assert!(decode(b"", b"!99999~").is_some_and(|d| d.width as usize <= MAX_SIDE));
    }
}
