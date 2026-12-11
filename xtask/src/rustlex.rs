//! A small Rust lexer for the static checks that read source as tokens: comments blanked, string, char and raw
//! literals kept whole (a brace or `;` inside one counts for nothing), lifetimes apart from char literals.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Ident,
    Punct(u8),
    Lit,
    Life,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Tok {
    pub(crate) kind: Kind,
    pub(crate) start: usize,
    pub(crate) end: usize,
}

pub(crate) fn ident_byte(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_' || c >= 0x80
}

/// `src` with every comment blanked (each byte but a newline a space; nested block comments too), and its tokens.
/// `None`: an unterminated comment or literal, or a stray `'`.
pub(crate) fn lex(src: &str) -> Option<(String, Vec<Tok>)> {
    let b = src.as_bytes();
    let mut out = b.to_vec();
    let mut toks = Vec::new();
    let mut i = 0;
    let blank = |out: &mut Vec<u8>, from: usize, to: usize| {
        for c in &mut out[from..to] {
            if *c != b'\n' {
                *c = b' ';
            }
        }
    };
    // The end of a quoted literal whose opening quote is at `i` (escapes skip a byte).
    let quoted = |mut i: usize| -> Option<usize> {
        i += 1;
        while i < b.len() {
            match b[i] {
                b'\\' => i += 2,
                b'"' => return Some(i + 1),
                _ => i += 1,
            }
        }
        None
    };
    while i < b.len() {
        let c = b[i];
        let start = i;
        if c.is_ascii_whitespace() {
            i += 1;
        } else if b[i..].starts_with(b"//") {
            while i < b.len() && b[i] != b'\n' {
                i += 1;
            }
            blank(&mut out, start, i);
        } else if b[i..].starts_with(b"/*") {
            let mut depth = 0usize;
            loop {
                if i >= b.len() {
                    return None;
                }
                if b[i..].starts_with(b"/*") {
                    depth += 1;
                    i += 2;
                } else if b[i..].starts_with(b"*/") {
                    depth -= 1;
                    i += 2;
                    if depth == 0 {
                        break;
                    }
                } else {
                    i += 1;
                }
            }
            blank(&mut out, start, i);
        } else if ident_byte(c) && !c.is_ascii_digit() {
            while i < b.len() && ident_byte(b[i]) {
                i += 1;
            }
            let word = &src[start..i];
            let next = b.get(i).copied();
            if matches!(word, "r" | "br" | "cr") && matches!(next, Some(b'"' | b'#')) {
                let mut j = i;
                while j < b.len() && b[j] == b'#' {
                    j += 1;
                }
                if b.get(j) == Some(&b'"') {
                    // A raw string: no escapes, ends at `"` and as many `#`.
                    let close: Vec<u8> = std::iter::once(b'"').chain(std::iter::repeat_n(b'#', j - i)).collect();
                    let end = b[j + 1..].windows(close.len()).position(|w| w == close.as_slice())?;
                    i = j + 1 + end + close.len();
                    toks.push(Tok { kind: Kind::Lit, start, end: i });
                    continue;
                }
                if word == "r" && j == i + 1 && b.get(j).is_some_and(|&c| ident_byte(c)) {
                    // A raw identifier: `r#name` is the identifier `name`.
                    let s = j;
                    i = j;
                    while i < b.len() && ident_byte(b[i]) {
                        i += 1;
                    }
                    toks.push(Tok { kind: Kind::Ident, start: s, end: i });
                    continue;
                }
                return None;
            }
            if matches!(word, "b" | "c") && next == Some(b'"') {
                i = quoted(i)?;
                toks.push(Tok { kind: Kind::Lit, start, end: i });
                continue;
            }
            if word == "b" && next == Some(b'\'') {
                i = char_lit(b, i)?;
                toks.push(Tok { kind: Kind::Lit, start, end: i });
                continue;
            }
            toks.push(Tok { kind: Kind::Ident, start, end: i });
        } else if c.is_ascii_digit() {
            while i < b.len() && ident_byte(b[i]) {
                i += 1;
            }
            toks.push(Tok { kind: Kind::Lit, start, end: i });
        } else if c == b'"' {
            i = quoted(i)?;
            toks.push(Tok { kind: Kind::Lit, start, end: i });
        } else if c == b'\'' {
            if let Some(end) = char_lit(b, i) {
                i = end;
                toks.push(Tok { kind: Kind::Lit, start, end: i });
            } else {
                // A lifetime or label: `'` and an identifier.
                i += 1;
                let s = i;
                while i < b.len() && ident_byte(b[i]) {
                    i += 1;
                }
                if i == s {
                    return None;
                }
                toks.push(Tok { kind: Kind::Life, start, end: i });
            }
        } else {
            i += 1;
            toks.push(Tok { kind: Kind::Punct(c), start, end: i });
        }
    }
    Some((String::from_utf8(out).ok()?, toks))
}

/// The end of the char literal whose `'` is at `i` (`'x'`, `'\n'`, `'\''`, `'\u{1F600}'`, a multi-byte char), or
/// `None` when the `'` starts a lifetime instead.
pub(crate) fn char_lit(b: &[u8], i: usize) -> Option<usize> {
    if b.get(i + 1) == Some(&b'\\') {
        let mut j = i + 3;
        while j < b.len() && b[j] != b'\'' && b[j] != b'\n' {
            j += 1;
        }
        return (b.get(j) == Some(&b'\'')).then_some(j + 1);
    }
    let first = *b.get(i + 1)?;
    let len = match first {
        0..=0x7f => 1,
        0xc0..=0xdf => 2,
        0xe0..=0xef => 3,
        _ => 4,
    };
    (b.get(i + 1 + len) == Some(&b'\'') && first != b'\'').then_some(i + 2 + len)
}

/// The index just past the group that opens at `toks[i]` (`(`, `[` or `{`; any bracket kind counts toward the
/// depth), or `None` when it is not closed.
pub(crate) fn close_of(toks: &[Tok], i: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (k, t) in toks.iter().enumerate().skip(i) {
        if let Kind::Punct(c) = t.kind {
            match c {
                b'(' | b'[' | b'{' => depth += 1,
                b')' | b']' | b'}' => {
                    depth = depth.checked_sub(1)?;
                    if depth == 0 {
                        return Some(k + 1);
                    }
                }
                _ => {}
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    // no spec clause: literals, comments and lifetimes lex as Rust reads them
    #[test]
    fn the_lexer_keeps_braces_in_literals_out() {
        let (blank, toks) = lex("let a = '}'; let b = b'{'; 'outer: loop {} // }\nlet s = br##\"}\"#\"##; /* } /* } */ } */ r#fn").unwrap();
        let braces = toks.iter().filter(|t| matches!(t.kind, Kind::Punct(b'{' | b'}'))).count();
        assert_eq!(braces, 2);
        assert!(!blank.contains("// }"));
        assert_eq!(toks.iter().filter(|t| t.kind == Kind::Life).count(), 1);
        assert_eq!(&blank[toks.last().unwrap().start..toks.last().unwrap().end], "fn");
        assert!(lex("let c = '").is_none());
        assert!(lex("\"open").is_none());
        assert_eq!(char_lit("'é'".as_bytes(), 0), Some(4));
        assert_eq!(char_lit(b"'\\u{1F600}'", 0), Some(11));
    }
}
