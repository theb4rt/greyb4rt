//! Kitty graphics protocol: <https://sw.kovidgoyal.net/kitty/graphics-protocol/>

use std::collections::HashMap;
use std::io::Read;
use std::sync::Arc;

use alacritty_terminal::term::Term;
use gtk::prelude::*;
use gtk::{gdk, gio, glib};

use super::{Graphics, Image, PlaceRequest};

/// A chunked transmission (`m=1`) still being received.
pub struct Pending {
    keys: Keys,
    data: Vec<u8>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Keys(HashMap<char, String>);

impl Keys {
    fn char(&self, k: char, default: char) -> char {
        self.0.get(&k).and_then(|v| v.chars().next()).unwrap_or(default)
    }
    fn num(&self, k: char) -> u32 {
        self.0.get(&k).and_then(|v| v.parse().ok()).unwrap_or(0)
    }
}

/// `a=T,f=100,i=3;<base64>` → (keys, payload).
pub fn parse(body: &[u8]) -> (Keys, &[u8]) {
    let (head, payload) = match body.iter().position(|&b| b == b';') {
        Some(i) => (&body[..i], &body[i + 1..]),
        None => (body, &body[body.len()..]),
    };
    let mut keys = HashMap::new();
    for kv in head.split(|&b| b == b',') {
        let Ok(kv) = std::str::from_utf8(kv) else { continue };
        if let Some((k, v)) = kv.split_once('=')
            && let Some(c) = k.chars().next()
        {
            keys.insert(c, v.to_string());
        }
    }
    (Keys(keys), payload)
}

fn reply(keys: &Keys, id: u32, msg: &str) -> Option<Vec<u8>> {
    let quiet = keys.num('q');
    let number = keys.num('I');
    if (id == 0 && number == 0) || quiet >= 2 || (quiet == 1 && msg == "OK") {
        return None;
    }
    let mut head = format!("i={id}");
    if number != 0 {
        head.push_str(&format!(",I={number}"));
    }
    let p = keys.num('p');
    if p != 0 {
        head.push_str(&format!(",p={p}"));
    }
    Some(format!("\x1b_G{head};{msg}\x1b\\").into_bytes())
}

/// A file path sent with `t=f` / `t=t`: only regular files, `t=t` only
/// from temp dirs (it is deleted after reading, as the spec asks).
fn read_file(path: &str, temp: bool) -> Result<Vec<u8>, &'static str> {
    let p = std::path::Path::new(path);
    let meta = std::fs::metadata(p).map_err(|_| "EBADF:cannot read file")?;
    if !meta.is_file() {
        return Err("EBADF:not a regular file");
    }
    if meta.len() as usize > crate::terminal::osc::MAX_GRAPHICS {
        return Err("EFBIG:file too large");
    }
    let in_temp = ["/tmp/", "/dev/shm/", "/var/tmp/"].iter().any(|d| path.starts_with(d))
        || std::env::var("TMPDIR").is_ok_and(|t| !t.is_empty() && path.starts_with(&t));
    if temp && !(in_temp && path.contains("tty-graphics-protocol")) {
        return Err("EPERM:temporary file outside temp dir");
    }
    let mut data = Vec::new();
    std::fs::File::open(p)
        .and_then(|mut f| f.read_to_end(&mut data))
        .map_err(|_| "EBADF:cannot read file")?;
    if temp {
        let _ = std::fs::remove_file(p);
    }
    Ok(data)
}

fn inflate(data: Vec<u8>) -> Result<Vec<u8>, &'static str> {
    let input = gio::MemoryInputStream::from_bytes(&glib::Bytes::from_owned(data));
    let conv = gio::ZlibDecompressor::new(gio::ZlibCompressorFormat::Zlib);
    let stream = gio::ConverterInputStream::new(&input, &conv);
    let mut out = Vec::new();
    let mut buf = vec![0u8; 1 << 16];
    loop {
        match stream.read(&mut buf, None::<&gio::Cancellable>) {
            Ok(0) => break,
            Ok(n) => {
                out.extend_from_slice(&buf[..n]);
                if out.len() > crate::terminal::osc::MAX_GRAPHICS {
                    return Err("EFBIG:image too large");
                }
            }
            Err(_) => return Err("EINVAL:bad zlib data"),
        }
    }
    Ok(out)
}

fn decode(keys: &Keys, payload: &[u8]) -> Result<Image, &'static str> {
    let text = std::str::from_utf8(payload).map_err(|_| "EINVAL:bad base64")?;
    let raw = glib::base64_decode(text);
    let mut data = match keys.char('t', 'd') {
        'd' => raw,
        f @ ('f' | 't') => {
            let path = String::from_utf8(raw).map_err(|_| "EINVAL:bad path")?;
            read_file(&path, f == 't')?
        }
        _ => return Err("EINVAL:transmission medium not supported"),
    };
    if keys.char('o', '\0') == 'z' {
        data = inflate(data)?;
    }
    let (w, h) = (keys.num('s'), keys.num('v'));
    match keys.num('f') {
        100 => Image::from_encoded(data).ok_or("EINVAL:cannot decode image"),
        24 => Image::from_raw(w, h, data, gdk::MemoryFormat::R8g8b8, 3).ok_or("ENODATA:insufficient image data"),
        0 | 32 => Image::from_raw(w, h, data, gdk::MemoryFormat::R8g8b8a8, 4).ok_or("ENODATA:insufficient image data"),
        _ => Err("EINVAL:unknown format"),
    }
}

pub struct Outcome {
    /// Answer to write back to the PTY.
    pub reply: Option<Vec<u8>>,
    /// Bytes to feed the parser (cursor movement after a placement).
    pub feed: Vec<u8>,
}

/// Handle one APC `G…` command.
pub fn handle<T>(g: &mut Graphics, term: &Term<T>, body: &[u8]) -> Outcome {
    let (mut keys, payload) = parse(body);
    let mut payload = payload.to_vec();
    let more = keys.num('m') == 1;

    // Chunking: the first chunk carries the keys, the rest only data.
    if let Some(mut pending) = g.pending.take() {
        pending.data.extend_from_slice(&payload);
        if more {
            if pending.data.len() > crate::terminal::osc::MAX_GRAPHICS {
                return Outcome { reply: None, feed: Vec::new() };
            }
            g.pending = Some(pending);
            return Outcome { reply: None, feed: Vec::new() };
        }
        let q = keys.0.remove(&'q');
        keys = pending.keys;
        if let Some(q) = q {
            keys.0.insert('q', q);
        }
        payload = pending.data;
    } else if more {
        g.pending = Some(Pending { keys, data: payload });
        return Outcome { reply: None, feed: Vec::new() };
    }

    let action = keys.char('a', 't');
    let mut id = keys.num('i');
    if id == 0 && keys.num('I') != 0 && matches!(action, 't' | 'T') {
        id = g.auto_id();
    }
    let none = |reply| Outcome { reply, feed: Vec::new() };

    match action {
        'q' => match decode(&keys, &payload) {
            Ok(_) => none(reply(&keys, id, "OK")),
            Err(e) => none(reply(&keys, id, e)),
        },
        't' | 'T' => {
            let image = match decode(&keys, &payload) {
                Ok(img) => Arc::new(img),
                Err(e) => return none(reply(&keys, id, e)),
            };
            if id != 0 {
                g.store(id, image.clone());
            }
            let feed = if action == 'T' && keys.num('U') == 0 {
                g.place(term, request(&keys, image, id))
            } else {
                Vec::new()
            };
            Outcome { reply: reply(&keys, id, "OK"), feed }
        }
        'p' => {
            let Some(image) = g.images.get(&id).cloned() else {
                return none(reply(&keys, id, "ENOENT:image not found"));
            };
            if keys.num('U') != 0 {
                return none(reply(&keys, id, "OK"));
            }
            let feed = g.place(term, request(&keys, image, id));
            Outcome { reply: reply(&keys, id, "OK"), feed }
        }
        'd' => {
            let what = keys.char('d', 'a');
            let free = what.is_ascii_uppercase();
            match what.to_ascii_lowercase() {
                'i' | 'n' => g.delete_images(Some(id), free),
                _ => g.delete_images(None, free),
            }
            none(None)
        }
        _ => none(reply(&keys, id, "EINVAL:unsupported action")),
    }
}

fn request(keys: &Keys, image: Arc<Image>, id: u32) -> PlaceRequest {
    let src = ['x', 'y', 'w', 'h']
        .iter()
        .any(|k| keys.0.contains_key(k))
        .then(|| (keys.num('x'), keys.num('y'), keys.num('w'), keys.num('h')));
    PlaceRequest {
        image,
        image_id: id,
        placement_id: keys.num('p'),
        src,
        cols: keys.num('c'),
        rows: keys.num('r'),
        offset: (keys.num('X'), keys.num('Y')),
        move_cursor: keys.num('C') != 1,
        sixel: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_keys_and_payload() {
        let (k, p) = parse(b"a=T,f=100,i=31,q=2;AAAA");
        assert_eq!(k.char('a', 't'), 'T');
        assert_eq!(k.num('f'), 100);
        assert_eq!(k.num('i'), 31);
        assert_eq!(p, b"AAAA");
        let (k, p) = parse(b"a=d");
        assert_eq!(k.char('d', 'a'), 'a');
        assert!(p.is_empty());
    }

    #[test]
    fn replies() {
        let (k, _) = parse(b"a=q,i=31");
        assert_eq!(reply(&k, 31, "OK").unwrap(), b"\x1b_Gi=31;OK\x1b\\");
        let (k, _) = parse(b"a=q,i=31,q=1");
        assert!(reply(&k, 31, "OK").is_none());
        assert!(reply(&k, 31, "EINVAL:x").is_some());
        let (k, _) = parse(b"a=T");
        assert!(reply(&k, 0, "OK").is_none());
    }

    #[test]
    fn raw_rgb_decode() {
        // 1x1 RGB pixel "AAAA" = 00 00 00; 2x1 RGBA = 8 bytes.
        let (k, p) = parse(b"f=24,s=1,v=1;AAAA");
        let img = decode(&k, p).unwrap();
        assert_eq!((img.width, img.height), (1, 1));
        let (k, p) = parse(b"f=32,s=2,v=2;AAAA");
        assert_eq!(decode(&k, p).err(), Some("ENODATA:insufficient image data"));
    }
}
