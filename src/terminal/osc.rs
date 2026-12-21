//! Side-channel scanner for OSC sequences that alacritty_terminal ignores:
//! OSC 7 (working directory) and OSC 133 (semantic prompt marks).
//!
//! The scanner sees the raw PTY byte stream (the same bytes are still fed to
//! the VT parser) and reports each event with the byte offset just past the
//! sequence terminator, so the caller can split parsing at that point.

use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OscEvent {
    Cwd(PathBuf),
    PromptStart,
    CommandStart,
    CommandEnd(Option<i32>),
    /// Desktop notification request (OSC 9 / OSC 777;notify). AI agents use
    /// these to say "I need you".
    Notify(String),
    /// Kitty graphics command: APC `G<keys>;<payload>` (without the `G`).
    Graphics(Vec<u8>),
    /// Sixel image: DCS `<params> q <data>`.
    Sixel { params: Vec<u8>, data: Vec<u8> },
    /// ED 2 (`false`) / ED 3 (`true`): screen / scrollback erased.
    Clear(bool),
    /// RIS (`ESC c`).
    Reset,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum State {
    #[default]
    Ground,
    Esc,
    Osc,
    OscEsc,
    Csi,
    Apc,
    ApcEsc,
    /// DCS header (parameters) before the final byte.
    Dcs,
    DcsData,
    DcsEsc,
    /// A string we don't care about (non-graphics APC/DCS, SOS, PM).
    Ignore,
    IgnoreEsc,
}

const MAX_OSC: usize = 4096;
/// Images bigger than this are dropped (kitty chunks are ~4 KB each).
pub const MAX_GRAPHICS: usize = 64 << 20;

#[derive(Debug, Default)]
pub struct OscScanner {
    state: State,
    buf: Vec<u8>,
    params: Vec<u8>,
    overflow: bool,
    sixel: bool,
}

impl OscScanner {
    pub fn new() -> Self {
        Self::default()
    }

    /// The state after ESC + `b`.
    fn after_esc(&mut self, b: u8, i: usize, out: &mut Vec<(usize, OscEvent)>) -> State {
        self.buf.clear();
        self.params.clear();
        self.overflow = false;
        match b {
            b']' => State::Osc,
            b'[' => State::Csi,
            b'_' => State::Apc,
            b'P' => State::Dcs,
            b'X' | b'^' => State::Ignore,
            b'c' => {
                out.push((i + 1, OscEvent::Reset));
                State::Ground
            }
            0x1b => State::Esc,
            _ => State::Ground,
        }
    }

    fn push(&mut self, b: u8, limit: usize) {
        if self.buf.len() < limit {
            self.buf.push(b);
        } else {
            self.overflow = true;
        }
    }

    /// Scan `bytes`, returning `(end_offset, event)` pairs.
    pub fn feed(&mut self, bytes: &[u8]) -> Vec<(usize, OscEvent)> {
        let mut out = Vec::new();
        for (i, &b) in bytes.iter().enumerate() {
            self.state = match self.state {
                State::Ground => {
                    if b == 0x1b {
                        State::Esc
                    } else {
                        State::Ground
                    }
                }
                State::Esc => self.after_esc(b, i, &mut out),
                State::Osc => match b {
                    0x07 => {
                        self.finish(i + 1, &mut out);
                        State::Ground
                    }
                    0x1b => State::OscEsc,
                    // CAN / SUB abort the sequence.
                    0x18 | 0x1a => State::Ground,
                    _ => {
                        self.push(b, MAX_OSC);
                        State::Osc
                    }
                },
                State::OscEsc => {
                    if b == b'\\' {
                        self.finish(i + 1, &mut out);
                        State::Ground
                    } else {
                        // ESC inside an OSC starts a new sequence.
                        self.after_esc(b, i, &mut out)
                    }
                }
                State::Csi => match b {
                    0x30..=0x3f | 0x20..=0x2f => {
                        self.push(b, 32);
                        State::Csi
                    }
                    0x40..=0x7e => {
                        if b == b'J' && !self.overflow {
                            match self.buf.as_slice() {
                                b"2" => out.push((i + 1, OscEvent::Clear(false))),
                                b"3" => out.push((i + 1, OscEvent::Clear(true))),
                                _ => {}
                            }
                        }
                        State::Ground
                    }
                    0x1b => State::Esc,
                    // C0 controls execute inside CSI without ending it.
                    0x00..=0x1f => State::Csi,
                    _ => State::Ground,
                },
                State::Apc => match b {
                    0x1b => State::ApcEsc,
                    0x18 | 0x1a => State::Ground,
                    _ => {
                        // Only kitty graphics (`G…`) is kept.
                        if self.buf.is_empty() && !self.overflow && b != b'G' {
                            State::Ignore
                        } else {
                            self.push(b, MAX_GRAPHICS);
                            State::Apc
                        }
                    }
                },
                State::ApcEsc => {
                    if b == b'\\' {
                        if !self.overflow && self.buf.first() == Some(&b'G') {
                            out.push((i + 1, OscEvent::Graphics(self.buf[1..].to_vec())));
                        }
                        self.buf = Vec::new();
                        State::Ground
                    } else {
                        self.after_esc(b, i, &mut out)
                    }
                }
                State::Dcs => match b {
                    b'0'..=b'9' | b';' => {
                        self.params.push(b);
                        if self.params.len() > 32 { State::Ignore } else { State::Dcs }
                    }
                    b'q' => {
                        self.sixel = true;
                        State::DcsData
                    }
                    0x1b => State::IgnoreEsc,
                    _ => State::Ignore,
                },
                State::DcsData => match b {
                    0x1b => State::DcsEsc,
                    0x18 | 0x1a => State::Ground,
                    _ => {
                        self.push(b, MAX_GRAPHICS);
                        State::DcsData
                    }
                },
                State::DcsEsc => {
                    if b == b'\\' {
                        if self.sixel && !self.overflow {
                            out.push((
                                i + 1,
                                OscEvent::Sixel {
                                    params: std::mem::take(&mut self.params),
                                    data: std::mem::take(&mut self.buf),
                                },
                            ));
                        }
                        self.sixel = false;
                        self.buf = Vec::new();
                        State::Ground
                    } else {
                        self.sixel = false;
                        self.after_esc(b, i, &mut out)
                    }
                }
                State::Ignore => match b {
                    0x1b => State::IgnoreEsc,
                    0x18 | 0x1a => State::Ground,
                    _ => State::Ignore,
                },
                State::IgnoreEsc => {
                    if b == b'\\' { State::Ground } else { self.after_esc(b, i, &mut out) }
                }
            };
        }
        out
    }

    fn finish(&mut self, end: usize, out: &mut Vec<(usize, OscEvent)>) {
        if self.overflow {
            return;
        }
        if let Some(ev) = parse_osc(&self.buf) {
            out.push((end, ev));
        }
    }
}

fn parse_osc(body: &[u8]) -> Option<OscEvent> {
    let s = std::str::from_utf8(body).ok()?;
    let (num, rest) = s.split_once(';').unwrap_or((s, ""));
    match num {
        "7" => parse_file_url(rest).map(OscEvent::Cwd),
        "133" => {
            let mut parts = rest.split(';');
            match parts.next()? {
                "A" => Some(OscEvent::PromptStart),
                "C" => Some(OscEvent::CommandStart),
                "D" => Some(OscEvent::CommandEnd(
                    parts.next().and_then(|c| c.trim().parse().ok()),
                )),
                _ => None,
            }
        }
        // OSC 9;<text> (iTerm2). OSC 9;4;... is ConEmu progress, not a notification.
        "9" if !rest.starts_with("4;") && !rest.is_empty() => Some(OscEvent::Notify(rest.to_string())),
        // OSC 777;notify;<title>;<body> (urxvt / Ghostty).
        "777" => {
            let mut parts = rest.splitn(3, ';');
            if parts.next()? != "notify" {
                return None;
            }
            let title = parts.next().unwrap_or("");
            let body = parts.next().unwrap_or("");
            let text = match (title.is_empty(), body.is_empty()) {
                (false, false) => format!("{title}: {body}"),
                (false, true) => title.to_string(),
                _ => body.to_string(),
            };
            Some(OscEvent::Notify(text))
        }
        _ => None,
    }
}

/// `file://host/path%20with%20spaces` -> `/path with spaces`
fn parse_file_url(url: &str) -> Option<PathBuf> {
    let rest = url.strip_prefix("file://").or_else(|| url.strip_prefix("kitty-shell-cwd://"))?;
    let path = &rest[rest.find('/')?..];
    let decoded = percent_decode(path)?;
    Some(PathBuf::from(decoded))
}

fn percent_decode(s: &str) -> Option<String> {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn graphics_sequences() {
        let mut s = OscScanner::new();
        // Kitty APC split across reads, a non-graphics APC, a sixel DCS, clear.
        let ev = s.feed(b"a\x1b_Ga=T,f=100;iVBO");
        assert!(ev.is_empty());
        let input = b"Rw==\x1b\\b\x1b_other\x1b\\\x1bP0;1;0q#0;2;0;0;0~-\x1b\\\x1b[H\x1b[2J\x1b[3Jz\x1bc";
        let ev = s.feed(input);
        let kinds: Vec<_> = ev.iter().map(|e| e.1.clone()).collect();
        assert_eq!(
            kinds,
            vec![
                OscEvent::Graphics(b"a=T,f=100;iVBORw==".to_vec()),
                OscEvent::Sixel { params: b"0;1;0".to_vec(), data: b"#0;2;0;0;0~-".to_vec() },
                OscEvent::Clear(false),
                OscEvent::Clear(true),
                OscEvent::Reset,
            ]
        );
        assert_eq!(&input[ev[0].0..ev[0].0 + 1], b"b");
        // OSC still works after all that.
        let ev = s.feed(b"\x1b]7;file:///tmp\x07");
        assert_eq!(ev[0].1, OscEvent::Cwd("/tmp".into()));
    }

    #[test]
    fn osc7_bel_and_st() {
        let mut s = OscScanner::new();
        let input = b"hi\x1b]7;file://box/home/b4rt/my%20dir\x07rest";
        let ev = s.feed(input);
        assert_eq!(ev.len(), 1);
        assert_eq!(ev[0].1, OscEvent::Cwd("/home/b4rt/my dir".into()));
        assert_eq!(&input[ev[0].0..], b"rest");

        let ev = s.feed(b"\x1b]7;file:///tmp\x1b\\");
        assert_eq!(ev[0].1, OscEvent::Cwd("/tmp".into()));
    }

    #[test]
    fn osc133_marks_split_across_reads() {
        let mut s = OscScanner::new();
        assert!(s.feed(b"\x1b]13").is_empty());
        let ev = s.feed(b"3;A\x07\x1b]133;C\x07\x1b]133;D;127\x07\x1b]133;D\x07");
        let evs: Vec<_> = ev.into_iter().map(|(_, e)| e).collect();
        assert_eq!(
            evs,
            vec![
                OscEvent::PromptStart,
                OscEvent::CommandStart,
                OscEvent::CommandEnd(Some(127)),
                OscEvent::CommandEnd(None)
            ]
        );
    }

    #[test]
    fn ignores_other_sequences() {
        let mut s = OscScanner::new();
        assert!(s.feed(b"\x1b]0;title\x07\x1b[31mred\x1b[0m").is_empty());
    }

    #[test]
    fn percent_decoding() {
        assert_eq!(percent_decode("/a%2Fb%20c").unwrap(), "/a/b c");
        assert_eq!(percent_decode("/plain").unwrap(), "/plain");
    }

    #[test]
    fn notifications() {
        let mut sc = OscScanner::new();
        let ev = sc.feed(b"\x1b]9;Claude needs your permission\x07");
        assert_eq!(ev[0].1, OscEvent::Notify("Claude needs your permission".into()));
        let ev = sc.feed(b"\x1b]777;notify;Claude Code;waiting for input\x1b\\");
        assert_eq!(ev[0].1, OscEvent::Notify("Claude Code: waiting for input".into()));
        // ConEmu progress is not a notification.
        assert!(sc.feed(b"\x1b]9;4;1;50\x07").is_empty());
    }
}
