//! Kitty keyboard protocol (progressive enhancement, `CSI > flags u`).
//!
//! alacritty_terminal tracks the push/pop/query of the flags and exposes them
//! as `TermMode` bits; this module turns key events into `CSI … u` sequences
//! when an app (nvim, helix, Claude Code, fish, kakoune…) asks for them.
//! Spec: <https://sw.kovidgoyal.net/kitty/keyboard-protocol/>

use alacritty_terminal::term::TermMode;
use gtk::gdk::Key;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    Press,
    Repeat,
    Release,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct KMods {
    pub shift: bool,
    pub alt: bool,
    pub ctrl: bool,
    pub super_: bool,
    pub caps: bool,
    pub num: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct KeyInput {
    /// The keyval as produced (with shift applied: `A`, `!`).
    pub key: Key,
    /// The keyval of the same physical key without modifiers (`a`, `1`).
    pub unshifted: Key,
    pub mods: KMods,
    pub event: Event,
}

/// What to do with a key event.
#[derive(Debug, PartialEq, Eq)]
pub enum Out {
    Bytes(Vec<u8>),
    /// Not a kitty-encoded key: use the legacy encoder / input method.
    Legacy,
    /// Swallow (e.g. a release the app didn't ask for).
    Nothing,
}

enum Code {
    /// A key that produces text; the value is its unshifted code point.
    Text(u32),
    /// Keys with a legacy CSI form: `CSI 1;m A` or `CSI n;m ~`.
    Func(u32, char),
    /// Functional keys with a CSI u code (Escape, Enter, F13+, keypad…).
    U(u32),
    /// Modifier keys themselves (only reported with "all keys").
    Modifier(u32),
}

fn classify(key: Key, unshifted: Key) -> Option<Code> {
    use Code::*;
    Some(match key {
        Key::Escape => U(27),
        Key::Return => U(13),
        Key::Tab | Key::ISO_Left_Tab => U(9),
        Key::BackSpace => U(127),
        Key::Insert => Func(2, '~'),
        Key::Delete => Func(3, '~'),
        Key::Left => Func(1, 'D'),
        Key::Right => Func(1, 'C'),
        Key::Up => Func(1, 'A'),
        Key::Down => Func(1, 'B'),
        Key::Page_Up => Func(5, '~'),
        Key::Page_Down => Func(6, '~'),
        Key::Home => Func(1, 'H'),
        Key::End => Func(1, 'F'),
        Key::F1 => Func(1, 'P'),
        Key::F2 => Func(1, 'Q'),
        Key::F3 => Func(13, '~'),
        Key::F4 => Func(1, 'S'),
        Key::F5 => Func(15, '~'),
        Key::F6 => Func(17, '~'),
        Key::F7 => Func(18, '~'),
        Key::F8 => Func(19, '~'),
        Key::F9 => Func(20, '~'),
        Key::F10 => Func(21, '~'),
        Key::F11 => Func(23, '~'),
        Key::F12 => Func(24, '~'),
        Key::Caps_Lock => U(57358),
        Key::Scroll_Lock => U(57359),
        Key::Num_Lock => U(57360),
        Key::Print => U(57361),
        Key::Pause => U(57362),
        Key::Menu => U(57363),
        Key::KP_0 => U(57399),
        Key::KP_1 => U(57400),
        Key::KP_2 => U(57401),
        Key::KP_3 => U(57402),
        Key::KP_4 => U(57403),
        Key::KP_5 => U(57404),
        Key::KP_6 => U(57405),
        Key::KP_7 => U(57406),
        Key::KP_8 => U(57407),
        Key::KP_9 => U(57408),
        Key::KP_Decimal => U(57409),
        Key::KP_Divide => U(57410),
        Key::KP_Multiply => U(57411),
        Key::KP_Subtract => U(57412),
        Key::KP_Add => U(57413),
        Key::KP_Enter => U(57414),
        Key::KP_Equal => U(57415),
        Key::KP_Separator => U(57416),
        Key::KP_Left => U(57417),
        Key::KP_Right => U(57418),
        Key::KP_Up => U(57419),
        Key::KP_Down => U(57420),
        Key::KP_Page_Up => U(57421),
        Key::KP_Page_Down => U(57422),
        Key::KP_Home => U(57423),
        Key::KP_End => U(57424),
        Key::KP_Insert => U(57425),
        Key::KP_Delete => U(57426),
        Key::KP_Begin => U(57427),
        Key::AudioPlay => U(57428),
        Key::AudioPause => U(57429),
        Key::AudioStop => U(57432),
        Key::AudioForward => U(57433),
        Key::AudioRewind => U(57434),
        Key::AudioNext => U(57435),
        Key::AudioPrev => U(57436),
        Key::AudioRecord => U(57437),
        Key::AudioLowerVolume => U(57438),
        Key::AudioRaiseVolume => U(57439),
        Key::AudioMute => U(57440),
        Key::Shift_L => Modifier(57441),
        Key::Control_L => Modifier(57442),
        Key::Alt_L => Modifier(57443),
        Key::Super_L => Modifier(57444),
        Key::Hyper_L => Modifier(57445),
        Key::Meta_L => Modifier(57446),
        Key::Shift_R => Modifier(57447),
        Key::Control_R => Modifier(57448),
        Key::Alt_R => Modifier(57449),
        Key::Super_R => Modifier(57450),
        Key::Hyper_R => Modifier(57451),
        Key::Meta_R => Modifier(57452),
        Key::ISO_Level3_Shift => Modifier(57453),
        Key::ISO_Level5_Shift => Modifier(57454),
        _ => {
            if let Some(n) = fkey_number(key) {
                // F13..F35 → 57376..57398
                return (n >= 13).then(|| U(57376 + (n - 13)));
            }
            let base = unshifted.to_lower().to_unicode().or_else(|| key.to_lower().to_unicode())?;
            if base.is_control() {
                return None;
            }
            Text(base as u32)
        }
    })
}

fn fkey_number(key: Key) -> Option<u32> {
    let name = key.name()?;
    let n: u32 = name.strip_prefix('F')?.parse().ok()?;
    (1..=35).contains(&n).then_some(n)
}

fn is_keypad_text(key: Key) -> bool {
    matches!(
        key,
        Key::KP_0
            | Key::KP_1
            | Key::KP_2
            | Key::KP_3
            | Key::KP_4
            | Key::KP_5
            | Key::KP_6
            | Key::KP_7
            | Key::KP_8
            | Key::KP_9
            | Key::KP_Decimal
            | Key::KP_Divide
            | Key::KP_Multiply
            | Key::KP_Subtract
            | Key::KP_Add
            | Key::KP_Equal
            | Key::KP_Separator
    )
}

pub fn active(mode: TermMode) -> bool {
    mode.intersects(TermMode::KITTY_KEYBOARD_PROTOCOL)
}

pub fn encode(k: &KeyInput, mode: TermMode) -> Out {
    if !active(mode) {
        return Out::Legacy;
    }
    let all = mode.contains(TermMode::REPORT_ALL_KEYS_AS_ESC);
    let events = mode.contains(TermMode::REPORT_EVENT_TYPES);
    let alternates = mode.contains(TermMode::REPORT_ALTERNATE_KEYS);
    let with_text = mode.contains(TermMode::REPORT_ASSOCIATED_TEXT) && all;
    let release = k.event == Event::Release;
    if release && !events {
        return Out::Nothing;
    }
    let Some(code) = classify(k.key, k.unshifted) else {
        return if release { Out::Nothing } else { Out::Legacy };
    };
    let m = k.mods;
    let mut bits = m.shift as u32 | (m.alt as u32) << 1 | (m.ctrl as u32) << 2 | (m.super_ as u32) << 3;
    if all {
        bits |= (m.caps as u32) << 6 | (m.num as u32) << 7;
    }
    let chord = m.ctrl || m.alt || m.super_;
    // Legacy text / plain keys stay as they were unless "report all keys".
    let legacy_or_nothing = if release { Out::Nothing } else { Out::Legacy };
    match code {
        Code::Modifier(_) if !all => return legacy_or_nothing,
        Code::Text(_) if !all && !chord => return legacy_or_nothing,
        Code::U(13 | 9 | 127) if !all && bits == 0 => return legacy_or_nothing,
        Code::U(_) if !all && !chord && is_keypad_text(k.key) => return legacy_or_nothing,
        Code::Func(..) if !all && bits == 0 && !release => return Out::Legacy,
        _ => {}
    }

    let event_suffix = match k.event {
        Event::Press => String::new(),
        Event::Repeat if events => ":2".into(),
        Event::Repeat => String::new(),
        Event::Release => ":3".into(),
    };
    let mods_param = |force: bool| -> String {
        if bits == 0 && event_suffix.is_empty() && !force {
            String::new()
        } else {
            format!("{}{}", bits + 1, event_suffix)
        }
    };

    let out = match code {
        Code::Func(n, '~') => {
            let mp = mods_param(false);
            if mp.is_empty() { format!("\x1b[{n}~") } else { format!("\x1b[{n};{mp}~") }
        }
        Code::Func(_, letter) => {
            let mp = mods_param(false);
            if mp.is_empty() { format!("\x1b[{letter}") } else { format!("\x1b[1;{mp}{letter}") }
        }
        Code::Text(cp) | Code::U(cp) | Code::Modifier(cp) => {
            let mut key_part = cp.to_string();
            if alternates
                && m.shift
                && let Code::Text(_) = code
                && let Some(shifted) = k.key.to_unicode()
                && shifted as u32 != cp
                && !shifted.is_control()
            {
                key_part.push_str(&format!(":{}", shifted as u32));
            }
            let text = if with_text && !release && !m.ctrl && !m.alt && matches!(code, Code::Text(_)) {
                k.key.to_unicode().filter(|c| !c.is_control()).map(|c| (c as u32).to_string())
            } else {
                None
            };
            let mp = mods_param(text.is_some());
            match (mp.is_empty(), text) {
                (true, _) => format!("\x1b[{key_part}u"),
                (false, None) => format!("\x1b[{key_part};{mp}u"),
                (false, Some(t)) => format!("\x1b[{key_part};{mp};{t}u"),
            }
        }
    };
    Out::Bytes(out.into_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIS: TermMode = TermMode::DISAMBIGUATE_ESC_CODES;

    fn press(key: Key, unshifted: Key, mods: KMods) -> KeyInput {
        KeyInput { key, unshifted, mods, event: Event::Press }
    }
    fn s(o: Out) -> String {
        match o {
            Out::Bytes(b) => String::from_utf8(b).unwrap().replace('\x1b', "ESC"),
            Out::Legacy => "LEGACY".into(),
            Out::Nothing => "NOTHING".into(),
        }
    }
    const CTRL: KMods = KMods { ctrl: true, shift: false, alt: false, super_: false, caps: false, num: false };
    const SHIFT: KMods = KMods { shift: true, ctrl: false, alt: false, super_: false, caps: false, num: false };
    const ALT: KMods = KMods { alt: true, ctrl: false, shift: false, super_: false, caps: false, num: false };
    const NONE: KMods = KMods { alt: false, ctrl: false, shift: false, super_: false, caps: false, num: false };

    #[test]
    fn off_means_legacy() {
        assert_eq!(s(encode(&press(Key::a, Key::a, CTRL), TermMode::empty())), "LEGACY");
    }

    #[test]
    fn disambiguate() {
        // ctrl+i is no longer Tab, Esc is unambiguous, alt+a is not ESC a.
        assert_eq!(s(encode(&press(Key::i, Key::i, CTRL), DIS)), "ESC[105;5u");
        assert_eq!(s(encode(&press(Key::Escape, Key::Escape, NONE), DIS)), "ESC[27u");
        assert_eq!(s(encode(&press(Key::a, Key::a, ALT), DIS)), "ESC[97;3u");
        // ctrl+shift+a reports the unshifted key with both modifiers.
        let cs = KMods { ctrl: true, shift: true, ..NONE };
        assert_eq!(s(encode(&press(Key::A, Key::a, cs), DIS)), "ESC[97;6u");
        // shift+enter (Claude Code newline), ctrl+enter, shift+tab.
        assert_eq!(s(encode(&press(Key::Return, Key::Return, SHIFT), DIS)), "ESC[13;2u");
        assert_eq!(s(encode(&press(Key::Return, Key::Return, CTRL), DIS)), "ESC[13;5u");
        assert_eq!(s(encode(&press(Key::ISO_Left_Tab, Key::Tab, SHIFT), DIS)), "ESC[9;2u");
        // Plain typing, Enter, Tab, Backspace and arrows keep legacy bytes.
        assert_eq!(s(encode(&press(Key::a, Key::a, NONE), DIS)), "LEGACY");
        assert_eq!(s(encode(&press(Key::A, Key::a, SHIFT), DIS)), "LEGACY");
        assert_eq!(s(encode(&press(Key::Return, Key::Return, NONE), DIS)), "LEGACY");
        assert_eq!(s(encode(&press(Key::Up, Key::Up, NONE), DIS)), "LEGACY");
        // Modified functional keys.
        assert_eq!(s(encode(&press(Key::Up, Key::Up, CTRL), DIS)), "ESC[1;5A");
        assert_eq!(s(encode(&press(Key::Delete, Key::Delete, SHIFT), DIS)), "ESC[3;2~");
        assert_eq!(s(encode(&press(Key::F3, Key::F3, CTRL), DIS)), "ESC[13;5~");
        assert_eq!(s(encode(&press(Key::F13, Key::F13, NONE), DIS)), "ESC[57376u");
        // Releases are dropped unless event types were requested.
        let rel = KeyInput { event: Event::Release, ..press(Key::a, Key::a, CTRL) };
        assert_eq!(s(encode(&rel, DIS)), "NOTHING");
    }

    #[test]
    fn event_types() {
        let mode = DIS | TermMode::REPORT_EVENT_TYPES;
        let rel = KeyInput { event: Event::Release, ..press(Key::a, Key::a, CTRL) };
        assert_eq!(s(encode(&rel, mode)), "ESC[97;5:3u");
        let rep = KeyInput { event: Event::Repeat, ..press(Key::Escape, Key::Escape, NONE) };
        assert_eq!(s(encode(&rep, mode)), "ESC[27;1:2u");
        let up = KeyInput { event: Event::Release, ..press(Key::Left, Key::Left, NONE) };
        assert_eq!(s(encode(&up, mode)), "ESC[1;1:3D");
        // Plain text release isn't reported without "all keys".
        let t = KeyInput { event: Event::Release, ..press(Key::a, Key::a, NONE) };
        assert_eq!(s(encode(&t, mode)), "NOTHING");
    }

    #[test]
    fn all_keys_alternates_and_text() {
        let all = DIS | TermMode::REPORT_ALL_KEYS_AS_ESC;
        assert_eq!(s(encode(&press(Key::a, Key::a, NONE), all)), "ESC[97u");
        assert_eq!(s(encode(&press(Key::Return, Key::Return, NONE), all)), "ESC[13u");
        assert_eq!(s(encode(&press(Key::Shift_L, Key::Shift_L, SHIFT), all)), "ESC[57441;2u");
        let alt = all | TermMode::REPORT_ALTERNATE_KEYS;
        assert_eq!(s(encode(&press(Key::A, Key::a, SHIFT), alt)), "ESC[97:65;2u");
        let txt = all | TermMode::REPORT_ASSOCIATED_TEXT;
        assert_eq!(s(encode(&press(Key::a, Key::a, NONE), txt)), "ESC[97;1;97u");
        assert_eq!(s(encode(&press(Key::A, Key::a, SHIFT), txt)), "ESC[97;2;65u");
    }
}
