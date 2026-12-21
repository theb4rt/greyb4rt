//! Keyboard and mouse → xterm escape sequences.

use alacritty_terminal::term::TermMode;
use gtk::gdk::{Key, ModifierType};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Mods {
    pub shift: bool,
    pub alt: bool,
    pub ctrl: bool,
}

impl Mods {
    pub fn from_gdk(m: ModifierType) -> Self {
        Self {
            shift: m.contains(ModifierType::SHIFT_MASK),
            alt: m.contains(ModifierType::ALT_MASK),
            ctrl: m.contains(ModifierType::CONTROL_MASK),
        }
    }

    /// xterm modifier parameter (1 = none).
    fn param(self) -> u8 {
        1 + self.shift as u8 + 2 * self.alt as u8 + 4 * self.ctrl as u8
    }
}

fn csi_cursor(letter: char, mods: Mods, mode: TermMode) -> Vec<u8> {
    let m = mods.param();
    if m > 1 {
        format!("\x1b[1;{m}{letter}").into_bytes()
    } else if mode.contains(TermMode::APP_CURSOR) {
        format!("\x1bO{letter}").into_bytes()
    } else {
        format!("\x1b[{letter}").into_bytes()
    }
}

fn csi_tilde(n: u8, mods: Mods) -> Vec<u8> {
    let m = mods.param();
    if m > 1 {
        format!("\x1b[{n};{m}~").into_bytes()
    } else {
        format!("\x1b[{n}~").into_bytes()
    }
}

fn ss3_fn(letter: char, mods: Mods) -> Vec<u8> {
    let m = mods.param();
    if m > 1 {
        format!("\x1b[1;{m}{letter}").into_bytes()
    } else {
        format!("\x1bO{letter}").into_bytes()
    }
}

fn ctrl_byte(c: char) -> Option<u8> {
    Some(match c {
        'a'..='z' => c as u8 - b'a' + 1,
        'A'..='Z' => c as u8 - b'A' + 1,
        '@' | ' ' | '2' => 0,
        '[' | '3' => 0x1b,
        '\\' | '4' => 0x1c,
        ']' | '5' => 0x1d,
        '^' | '6' => 0x1e,
        '_' | '-' | '7' | '/' => 0x1f,
        '8' | '?' => 0x7f,
        _ => return None,
    })
}

/// Encode a key press. Returns `None` if the key produces nothing.
pub fn encode_key(key: Key, mods: Mods, mode: TermMode) -> Option<Vec<u8>> {
    let app_keypad = mode.contains(TermMode::APP_KEYPAD);
    let seq = match key {
        Key::Up | Key::KP_Up => csi_cursor('A', mods, mode),
        Key::Down | Key::KP_Down => csi_cursor('B', mods, mode),
        Key::Right | Key::KP_Right => csi_cursor('C', mods, mode),
        Key::Left | Key::KP_Left => csi_cursor('D', mods, mode),
        Key::Home | Key::KP_Home => csi_cursor('H', mods, mode),
        Key::End | Key::KP_End => csi_cursor('F', mods, mode),
        Key::Insert | Key::KP_Insert => csi_tilde(2, mods),
        Key::Delete | Key::KP_Delete => csi_tilde(3, mods),
        Key::Page_Up | Key::KP_Page_Up => csi_tilde(5, mods),
        Key::Page_Down | Key::KP_Page_Down => csi_tilde(6, mods),
        Key::F1 => ss3_fn('P', mods),
        Key::F2 => ss3_fn('Q', mods),
        Key::F3 => ss3_fn('R', mods),
        Key::F4 => ss3_fn('S', mods),
        Key::F5 => csi_tilde(15, mods),
        Key::F6 => csi_tilde(17, mods),
        Key::F7 => csi_tilde(18, mods),
        Key::F8 => csi_tilde(19, mods),
        Key::F9 => csi_tilde(20, mods),
        Key::F10 => csi_tilde(21, mods),
        Key::F11 => csi_tilde(23, mods),
        Key::F12 => csi_tilde(24, mods),
        Key::Return | Key::ISO_Enter => {
            let nl: &[u8] =
                if mode.contains(TermMode::LINE_FEED_NEW_LINE) { b"\r\n" } else { b"\r" };
            let mut v = Vec::new();
            if mods.alt {
                v.push(0x1b);
            }
            v.extend_from_slice(nl);
            v
        }
        Key::KP_Enter => {
            if app_keypad {
                b"\x1bOM".to_vec()
            } else {
                b"\r".to_vec()
            }
        }
        Key::BackSpace => {
            let b = if mods.ctrl { 0x08 } else { 0x7f };
            if mods.alt { vec![0x1b, b] } else { vec![b] }
        }
        Key::Tab | Key::ISO_Left_Tab | Key::KP_Tab => {
            if mods.shift || key == Key::ISO_Left_Tab {
                b"\x1b[Z".to_vec()
            } else if mods.alt {
                b"\x1b\t".to_vec()
            } else {
                b"\t".to_vec()
            }
        }
        Key::Escape => {
            if mods.alt { b"\x1b\x1b".to_vec() } else { b"\x1b".to_vec() }
        }
        _ => {
            let c = key.to_unicode()?;
            if c.is_control() {
                return None;
            }
            let mut v = Vec::new();
            if mods.alt {
                v.push(0x1b);
            }
            if mods.ctrl {
                // Shifted letters still map to the same control byte.
                let base = key.to_lower().to_unicode().unwrap_or(c);
                v.push(ctrl_byte(base).or_else(|| ctrl_byte(c))?);
            } else {
                let mut b = [0u8; 4];
                v.extend_from_slice(c.encode_utf8(&mut b).as_bytes());
            }
            v
        }
    };
    Some(seq)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseButton {
    Left,
    Middle,
    Right,
    WheelUp,
    WheelDown,
    /// Motion with no button pressed.
    None,
}

/// Encode a mouse report. `col`/`line` are 0-based viewport coordinates.
pub fn encode_mouse(
    button: MouseButton,
    pressed: bool,
    motion: bool,
    col: usize,
    line: usize,
    mods: Mods,
    mode: TermMode,
) -> Option<Vec<u8>> {
    let mut code: u32 = match button {
        MouseButton::Left => 0,
        MouseButton::Middle => 1,
        MouseButton::Right => 2,
        MouseButton::None => 3,
        MouseButton::WheelUp => 64,
        MouseButton::WheelDown => 65,
    };
    if motion {
        code += 32;
    }
    if mods.shift {
        code += 4;
    }
    if mods.alt {
        code += 8;
    }
    if mods.ctrl {
        code += 16;
    }
    let (x, y) = (col + 1, line + 1);
    if mode.contains(TermMode::SGR_MOUSE) {
        let suffix = if pressed || motion { 'M' } else { 'm' };
        Some(format!("\x1b[<{code};{x};{y}{suffix}").into_bytes())
    } else {
        if !pressed && !motion {
            // X10/normal encoding reports releases as button 3.
            code = (code & !3) | 3;
        }
        if x > 223 || y > 223 {
            return None;
        }
        Some(vec![b'\x1b', b'[', b'M', (32 + code) as u8, (32 + x) as u8, (32 + y) as u8])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: Mods = Mods { shift: false, alt: false, ctrl: false };

    #[test]
    fn arrows() {
        assert_eq!(encode_key(Key::Up, NONE, TermMode::empty()).unwrap(), b"\x1b[A");
        assert_eq!(encode_key(Key::Up, NONE, TermMode::APP_CURSOR).unwrap(), b"\x1bOA");
        let ctrl = Mods { ctrl: true, ..NONE };
        assert_eq!(encode_key(Key::Right, ctrl, TermMode::empty()).unwrap(), b"\x1b[1;5C");
    }

    #[test]
    fn control_chars() {
        let ctrl = Mods { ctrl: true, ..NONE };
        assert_eq!(encode_key(Key::c, ctrl, TermMode::empty()).unwrap(), vec![3]);
        assert_eq!(encode_key(Key::C, ctrl, TermMode::empty()).unwrap(), vec![3]);
        assert_eq!(encode_key(Key::space, ctrl, TermMode::empty()).unwrap(), vec![0]);
        assert_eq!(encode_key(Key::BackSpace, NONE, TermMode::empty()).unwrap(), vec![0x7f]);
        assert_eq!(encode_key(Key::BackSpace, ctrl, TermMode::empty()).unwrap(), vec![0x08]);
    }

    #[test]
    fn alt_prefix_and_text() {
        let alt = Mods { alt: true, ..NONE };
        assert_eq!(encode_key(Key::b, alt, TermMode::empty()).unwrap(), b"\x1bb");
        assert_eq!(encode_key(Key::ntilde, NONE, TermMode::empty()).unwrap(), "ñ".as_bytes());
        let shift = Mods { shift: true, ..NONE };
        assert_eq!(encode_key(Key::Tab, shift, TermMode::empty()).unwrap(), b"\x1b[Z");
    }

    #[test]
    fn function_keys() {
        assert_eq!(encode_key(Key::F1, NONE, TermMode::empty()).unwrap(), b"\x1bOP");
        assert_eq!(encode_key(Key::F5, NONE, TermMode::empty()).unwrap(), b"\x1b[15~");
        let shift = Mods { shift: true, ..NONE };
        assert_eq!(encode_key(Key::Delete, shift, TermMode::empty()).unwrap(), b"\x1b[3;2~");
    }

    #[test]
    fn mouse_sgr_and_x10() {
        let sgr = TermMode::SGR_MOUSE;
        assert_eq!(
            encode_mouse(MouseButton::Left, true, false, 0, 0, NONE, sgr).unwrap(),
            b"\x1b[<0;1;1M"
        );
        assert_eq!(
            encode_mouse(MouseButton::Left, false, false, 4, 2, NONE, sgr).unwrap(),
            b"\x1b[<0;5;3m"
        );
        assert_eq!(
            encode_mouse(MouseButton::WheelUp, true, false, 0, 0, NONE, sgr).unwrap(),
            b"\x1b[<64;1;1M"
        );
        assert_eq!(
            encode_mouse(MouseButton::Left, true, false, 0, 0, NONE, TermMode::empty()).unwrap(),
            vec![0x1b, b'[', b'M', 32, 33, 33]
        );
    }
}
