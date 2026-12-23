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

/// A comment extracted from Rust source with 1-based inclusive line numbers and raw text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CommentSpan {
    pub(crate) start_line: usize,
    pub(crate) end_line: usize,
    pub(crate) text: String,
}

pub(crate) fn ident_byte(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_' || c >= 0x80
}

fn blank(out: &mut [u8], from: usize, to: usize) {
    for c in &mut out[from..to] {
        if *c != b'\n' {
            *c = b' ';
        }
    }
}

/// The end of a quoted literal whose opening quote is at `i` (escapes skip a byte).
fn quoted(b: &[u8], mut i: usize) -> Option<usize> {
    i += 1;
    while i < b.len() {
        match b[i] {
            b'\\' => i += 2,
            b'"' => return Some(i + 1),
            _ => i += 1,
        }
    }
    None
}

/// Advance the 1-based line tracker to byte offset `pos`.
fn line_at(b: &[u8], pos: usize, line: &mut usize, line_pos: &mut usize) -> usize {
    *line += b[*line_pos..pos].iter().filter(|&&c| c == b'\n').count();
    *line_pos = pos;
    *line
}

/// The end of a nested `/* ... */` block comment starting at `start`.
fn scan_block_comment(b: &[u8], start: usize) -> Option<usize> {
    let mut i = start;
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
                return Some(i);
            }
        } else {
            i += 1;
        }
    }
}

/// An identifier, raw identifier, or prefixed string/char literal starting at `start`.
fn scan_ident(src: &str, b: &[u8], start: usize) -> Option<(Tok, usize)> {
    let mut i = start;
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
            let end = j + 1 + end + close.len();
            return Some((Tok { kind: Kind::Lit, start, end }, end));
        }
        if word == "r" && j == i + 1 && b.get(j).is_some_and(|&c| ident_byte(c)) {
            // A raw identifier: `r#name` is the identifier `name`.
            let mut end = j;
            while end < b.len() && ident_byte(b[end]) {
                end += 1;
            }
            return Some((Tok { kind: Kind::Ident, start: j, end }, end));
        }
        return None;
    }
    if matches!(word, "b" | "c") && next == Some(b'"') {
        let end = quoted(b, i)?;
        return Some((Tok { kind: Kind::Lit, start, end }, end));
    }
    if word == "b" && next == Some(b'\'') {
        let end = char_lit(b, i)?;
        return Some((Tok { kind: Kind::Lit, start, end }, end));
    }
    Some((Tok { kind: Kind::Ident, start, end: i }, i))
}

/// A char literal or lifetime/label starting at `'`.
fn scan_tick(b: &[u8], start: usize) -> Option<(Tok, usize)> {
    if let Some(end) = char_lit(b, start) {
        return Some((Tok { kind: Kind::Lit, start, end }, end));
    }
    let mut i = start + 1;
    let s = i;
    while i < b.len() && ident_byte(b[i]) {
        i += 1;
    }
    if i == s {
        return None;
    }
    Some((Tok { kind: Kind::Life, start, end: i }, i))
}

fn lex_inner(src: &str, mut comments: Option<&mut Vec<CommentSpan>>) -> Option<(String, Vec<Tok>)> {
    let b = src.as_bytes();
    let mut out = b.to_vec();
    let mut toks = Vec::new();
    let (mut i, mut line, mut line_pos) = (0usize, 1usize, 0usize);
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
            if let Some(cs) = comments.as_mut() {
                let ln = line_at(b, start, &mut line, &mut line_pos);
                cs.push(CommentSpan { start_line: ln, end_line: ln, text: src[start..i].to_string() });
            }
        } else if b[i..].starts_with(b"/*") {
            i = scan_block_comment(b, start)?;
            blank(&mut out, start, i);
            if let Some(cs) = comments.as_mut() {
                let sl = line_at(b, start, &mut line, &mut line_pos);
                let el = line_at(b, i, &mut line, &mut line_pos);
                cs.push(CommentSpan { start_line: sl, end_line: el, text: src[start..i].to_string() });
            }
        } else if ident_byte(c) && !c.is_ascii_digit() {
            let (tok, end) = scan_ident(src, b, start)?;
            toks.push(tok);
            i = end;
        } else if c.is_ascii_digit() {
            while i < b.len() && ident_byte(b[i]) {
                i += 1;
            }
            toks.push(Tok { kind: Kind::Lit, start, end: i });
        } else if c == b'"' {
            i = quoted(b, start)?;
            toks.push(Tok { kind: Kind::Lit, start, end: i });
        } else if c == b'\'' {
            let (tok, end) = scan_tick(b, start)?;
            toks.push(tok);
            i = end;
        } else {
            i += 1;
            toks.push(Tok { kind: Kind::Punct(c), start, end: i });
        }
    }
    Some((String::from_utf8(out).ok()?, toks))
}

/// `src` with every comment blanked (each byte but a newline a space; nested block comments too), and its tokens.
/// `None`: an unterminated comment or literal, or a stray `'`.
pub(crate) fn lex(src: &str) -> Option<(String, Vec<Tok>)> {
    lex_inner(src, None)
}

/// Every comment span in `src` (line, doc, and nested block comments), skipping strings, raw strings, C-strings,
/// char literals, and lifetimes. `None`: an unterminated comment or literal, or a stray `'`.
pub(crate) fn comments(src: &str) -> Option<Vec<CommentSpan>> {
    let mut out = Vec::new();
    lex_inner(src, Some(&mut out))?;
    Some(out)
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

    // no spec clause: comment extraction tracks nested blocks, doc comments, and skips all literal forms
    #[test]
    fn comments_extracts_spans_and_ignores_literals() {
        let src = concat!(
            "//! module doc\n",
            "/// item doc\n",
            "fn f<'a>() {\n",
            "    let a = r#\"// not a comment /* nope */\"#;\n",
            "    let b = cr#\"/* also not a comment */\"#;\n",
            "    let c = '/'; // trailing\n",
            "    /* outer\n",
            "       /* nested */\n",
            "       end */\n",
            "}\n",
        );
        let cs = comments(src).unwrap();
        assert_eq!(cs.len(), 4, "{cs:?}");
        assert_eq!(cs[0], CommentSpan { start_line: 1, end_line: 1, text: "//! module doc".into() });
        assert_eq!(cs[1], CommentSpan { start_line: 2, end_line: 2, text: "/// item doc".into() });
        assert_eq!(cs[2], CommentSpan { start_line: 6, end_line: 6, text: "// trailing".into() });
        assert_eq!(
            cs[3],
            CommentSpan { start_line: 7, end_line: 9, text: "/* outer\n       /* nested */\n       end */".into() }
        );
        assert!(comments("/* unclosed /* inner */").is_none());
    }
}
