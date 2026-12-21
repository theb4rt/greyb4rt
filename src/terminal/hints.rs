//! Hints: find URLs, paths, hashes, IPs… on screen and give each a label.

use std::sync::OnceLock;

use regex::Regex;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Url,
    Email,
    Path,
    Ip,
    Hash,
    Number,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// Byte range in the searched text.
    pub start: usize,
    pub end: usize,
    pub kind: Kind,
}

fn patterns() -> &'static [(Kind, Regex)] {
    static P: OnceLock<Vec<(Kind, Regex)>> = OnceLock::new();
    P.get_or_init(|| {
        let r = |s: &str| Regex::new(s).expect("hint regex");
        vec![
            (Kind::Url, r(r#"(?:https?|ftp|file|ssh|git|wss?)://[^\s<>"'`]+|www\.[\w-]+\.[^\s<>"'`]+"#)),
            (Kind::Email, r(r"[\w.+-]+@[\w-]+(?:\.[\w-]+)+")),
            (
                Kind::Path,
                r(r"(?:~|\.\.?)?/[\w.@+~-]+(?:/[\w.@+~-]*)*(?::\d+){0,2}|[\w.@+-]+(?:/[\w.@+-]+)+/?(?::\d+){0,2}"),
            ),
            (Kind::Ip, r(r"\b(?:\d{1,3}\.){3}\d{1,3}(?::\d{1,5})?\b")),
            (
                Kind::Ip,
                r(r"\b(?:[0-9a-fA-F]{1,4}:){7}[0-9a-fA-F]{1,4}\b|\b[0-9a-fA-F]{1,4}(?::[0-9a-fA-F]{1,4})*::(?:[0-9a-fA-F]{1,4}(?::[0-9a-fA-F]{1,4})*)?\b"),
            ),
            (Kind::Hash, r(r"\b[0-9a-f]{7,64}\b")),
            (Kind::Number, r(r"\b\d{4,}\b")),
        ]
    })
}

/// Drop trailing punctuation that is rarely part of the target.
fn trim_end(text: &str, start: usize, mut end: usize, kind: Kind) -> usize {
    if matches!(kind, Kind::Url | Kind::Path | Kind::Email) {
        while end > start {
            let c = text[..end].chars().next_back().unwrap();
            let unbalanced_paren = c == ')' && {
                let s = &text[start..end];
                s.matches('(').count() < s.matches(')').count()
            };
            if ".,;:!?'\"]}>".contains(c) || unbalanced_paren {
                end -= c.len_utf8();
            } else {
                break;
            }
        }
    }
    end
}

pub fn find(text: &str) -> Vec<Found> {
    let mut out: Vec<Found> = Vec::new();
    for (kind, re) in patterns() {
        for m in re.find_iter(text) {
            let end = trim_end(text, m.start(), m.end(), *kind);
            let s = &text[m.start()..end];
            if end <= m.start() {
                continue;
            }
            // A hash needs a letter (else it's a number) and a digit.
            if *kind == Kind::Hash
                && !(s.bytes().any(|b| b.is_ascii_alphabetic()) && s.bytes().any(|b| b.is_ascii_digit()))
            {
                continue;
            }
            if *kind == Kind::Path && (s == "/" || s.chars().all(|c| c == '/' || c == '.')) {
                continue;
            }
            let overlaps = out.iter().any(|f| m.start() < f.end && f.start < end);
            if !overlaps {
                out.push(Found { start: m.start(), end, kind: *kind });
            }
        }
    }
    out.sort_by_key(|f| f.start);
    out
}

const ALPHABET: &[u8] = b"asdfjklghqwertyuiopzxcvbnm";

/// Prefix-free labels: single letters while they fit, else two letters.
pub fn labels(n: usize) -> Vec<String> {
    if n <= ALPHABET.len() {
        return ALPHABET[..n].iter().map(|&c| (c as char).to_string()).collect();
    }
    let mut v = Vec::with_capacity(n);
    'outer: for &a in ALPHABET {
        for &b in ALPHABET {
            if v.len() == n {
                break 'outer;
            }
            v.push(format!("{}{}", a as char, b as char));
        }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(s: &str) -> Vec<(String, Kind)> {
        find(s).into_iter().map(|f| (s[f.start..f.end].to_string(), f.kind)).collect()
    }

    #[test]
    fn finds_common_things() {
        let t = texts("see https://github.com/b4rt/x (docs), mail me@b4rt.dev at 10.0.0.12:8080");
        assert_eq!(
            t,
            vec![
                ("https://github.com/b4rt/x".into(), Kind::Url),
                ("me@b4rt.dev".into(), Kind::Email),
                ("10.0.0.12:8080".into(), Kind::Ip),
            ]
        );
        let t = texts("error at src/terminal/widget.rs:120:5 and ~/x/y.toml, commit a4e895e pid 41234");
        assert_eq!(
            t,
            vec![
                ("src/terminal/widget.rs:120:5".into(), Kind::Path),
                ("~/x/y.toml".into(), Kind::Path),
                ("a4e895e".into(), Kind::Hash),
                ("41234".into(), Kind::Number),
            ]
        );
        assert_eq!(texts("ip fe80::1 time 22:09:45"), vec![("fe80::1".into(), Kind::Ip)]);
        assert_eq!(texts("deadbeef only letters? no: 1234567"), vec![("1234567".into(), Kind::Number)]);
        assert_eq!(texts("(https://a.io/x_(y))."), vec![("https://a.io/x_(y)".into(), Kind::Url)]);
    }

    #[test]
    fn labels_are_prefix_free() {
        assert_eq!(labels(3), vec!["a", "s", "d"]);
        let l = labels(40);
        assert_eq!(l.len(), 40);
        assert!(l.iter().all(|x| x.len() == 2));
        let mut d = l.clone();
        d.dedup();
        assert_eq!(d.len(), 40);
    }
}
