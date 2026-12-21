//! Plain-text URL detection on a terminal row.

const SCHEMES: &[&str] = &["https://", "http://", "file://", "ftp://", "ssh://", "git://", "mailto:"];

fn is_url_char(c: char) -> bool {
    !c.is_whitespace() && !matches!(c, '<' | '>' | '"' | '`' | '\'' | '{' | '}' | '|' | '\\' | '^')
}

/// Find a URL covering `col` in a row given as one entry per cell
/// (`(column, char)`). Returns `(first_col, last_col, url)`.
pub fn find_url(cells: &[(usize, char)], col: usize) -> Option<(usize, usize, String)> {
    let chars: Vec<char> = cells.iter().map(|c| c.1).collect();
    let text: String = chars.iter().collect();
    // Map char index -> byte index for scheme search.
    let byte_to_idx: Vec<usize> = {
        let mut v = vec![0; text.len() + 1];
        for (i, (b, _)) in text.char_indices().enumerate() {
            v[b] = i;
        }
        v[text.len()] = chars.len();
        v
    };
    for scheme in SCHEMES {
        let mut search_from = 0;
        while let Some(pos) = text[search_from..].find(scheme) {
            let start_b = search_from + pos;
            search_from = start_b + scheme.len();
            let start = byte_to_idx[start_b];
            let mut end = start;
            while end < chars.len() && is_url_char(chars[end]) {
                end += 1;
            }
            // Trim trailing punctuation and unbalanced closing brackets.
            while end > start + scheme.len() {
                let c = chars[end - 1];
                let opens = |o: char| chars[start..end].iter().filter(|&&x| x == o).count();
                let unbalanced = match c {
                    ')' => opens('(') < opens(')'),
                    ']' => opens('[') < opens(']'),
                    _ => false,
                };
                if matches!(c, '.' | ',' | ';' | ':' | '!' | '?') || unbalanced {
                    end -= 1;
                } else {
                    break;
                }
            }
            if end <= start + scheme.len() {
                continue;
            }
            let (c0, c1) = (cells[start].0, cells[end - 1].0);
            if (c0..=c1).contains(&col) {
                return Some((c0, c1, chars[start..end].iter().collect()));
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(s: &str) -> Vec<(usize, char)> {
        s.chars().enumerate().collect()
    }

    #[test]
    fn finds_url_under_column() {
        let r = row("see https://example.com/a(b). ok");
        let (c0, c1, url) = find_url(&r, 10).unwrap();
        assert_eq!(url, "https://example.com/a(b)");
        assert_eq!((c0, c1), (4, 27));
        assert!(find_url(&r, 1).is_none());
    }

    #[test]
    fn trims_trailing_paren() {
        let r = row("(visit http://x.io/path)");
        assert_eq!(find_url(&r, 10).unwrap().2, "http://x.io/path");
    }
}
