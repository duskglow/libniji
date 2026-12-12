//! The module-level items of one Rust file, on [`crate::rustlex`]: its free functions (module level is the file and
//! its inline `mod x { }` blocks), each with whether `#[test]` is on it, and everything else as item text. Whatever
//! the split cannot be sure of (an unlexable file, unbalanced braces, a `#[test]` on something else) is an
//! `Err` with the reason, never a silent skip; tests it cannot name are counted ([`Items::unread_tests`]).

use crate::rustlex::{Kind, Tok, close_of, lex};
use std::collections::BTreeSet;

/// A module-level free function of one file.
#[derive(Debug)]
pub(crate) struct Func {
    pub(crate) name: String,
    /// `#[test]` directly on it.
    pub(crate) test: bool,
    /// Its bytes in [`Items::blank`], its attributes included.
    pub(crate) from: usize,
    pub(crate) to: usize,
    /// Its body's tokens in [`Items::toks`], from `{` through `}`.
    pub(crate) body: std::ops::Range<usize>,
    /// The identifiers of its text (attributes, signature and body).
    pub(crate) idents: BTreeSet<String>,
}

/// One file's split ([`split`]).
#[derive(Debug, Default)]
pub(crate) struct Items {
    /// The source with comments blanked, and its tokens ([`crate::rustlex::lex`]).
    pub(crate) blank: String,
    pub(crate) toks: Vec<Tok>,
    pub(crate) funcs: Vec<Func>,
    /// The item text (everything outside the free functions, `mod x;` declarations and `use` items without a rename),
    /// and its identifiers.
    pub(crate) item: String,
    pub(crate) item_idents: BTreeSet<String>,
    /// `mod x;` declarations: the name and its `#[path]` value.
    pub(crate) decls: Vec<(String, Option<String>)>,
    /// Every module name the file declares, inline or not (libtest's path of a test holds some of them).
    pub(crate) mod_names: Vec<String>,
    /// Test-making attributes that are not the `#[test]` of a module-level free function (one in a macro body, a
    /// `tokio::test`, a `cfg_attr` naming one, ...): tests whose name and body the split does not read.
    pub(crate) unread_tests: usize,
}

impl Items {
    /// The text of token `t`.
    pub(crate) fn text(&self, t: &Tok) -> &str {
        &self.blank[t.start..t.end]
    }
}

/// An attribute's verdict: `#[test]`, another attribute that may make a test (its path's last segment holds `test`,
/// such as `tokio::test` or `rstest`, or a `cfg_attr` naming one), a `#[path = "..."]` value, or anything else.
#[derive(Debug, PartialEq, Eq)]
enum Attr {
    Test,
    TestLike,
    Path(String),
    Other,
}

fn attr_of(src: &str, toks: &[Tok]) -> Attr {
    let text = |t: &Tok| &src[t.start..t.end];
    let path: Vec<&str> = toks
        .iter()
        .take_while(|t| t.kind == Kind::Ident || t.kind == Kind::Punct(b':'))
        .filter(|t| t.kind == Kind::Ident)
        .map(text)
        .collect();
    match path.as_slice() {
        ["test"] if toks.len() == 1 => return Attr::Test,
        ["path"] => {
            if let [_, eq, lit] = toks {
                let v = text(lit);
                if eq.kind == Kind::Punct(b'=')
                    && lit.kind == Kind::Lit
                    && v.len() >= 2
                    && v.starts_with('"')
                    && v.ends_with('"')
                    && !v.contains('\\')
                {
                    return Attr::Path(v[1..v.len() - 1].to_string());
                }
            }
            return Attr::TestLike;
        }
        _ => {}
    }
    // A `cfg_attr` naming a test attribute may add one (`cfg_attr(unix, test)`); one whose condition is `test` is
    // unsure too.
    let testish = |s: &str| s.contains("test");
    if path.last().is_some_and(|s| testish(s))
        || (path == ["cfg_attr"] && toks.iter().any(|t| t.kind == Kind::Ident && testish(text(t))))
    {
        return Attr::TestLike;
    }
    Attr::Other
}

/// Splits one file (`name`, for the messages) into its module-level free functions and its item text. `Err`: what
/// the split cannot be sure of.
pub(crate) fn split(name: &str, src: &str) -> Result<Items, String> {
    let (blank, toks) =
        lex(src).ok_or_else(|| format!("{name}: cannot lex it (an unterminated comment or literal)"))?;
    let text = |t: &Tok| &blank[t.start..t.end];
    let is = |k: usize, s: &str| toks.get(k).is_some_and(|t| t.kind == Kind::Ident && text(t) == s);
    let punct = |k: usize, c: u8| toks.get(k).is_some_and(|t| t.kind == Kind::Punct(c));
    // Every attribute in the file that is or may be a test's: each must end up as the `#[test]` of a free function.
    let mut testish = 0usize;
    for k in 0..toks.len() {
        if is(k, "include") && punct(k + 1, b'!') {
            return Err(format!("{name}: `include!` pulls in code the walk does not read"));
        }
        if punct(k, b'#') && (punct(k + 1, b'[') || (punct(k + 1, b'!') && punct(k + 2, b'['))) {
            let open = if punct(k + 1, b'[') { k + 1 } else { k + 2 };
            let end = close_of(&toks, open).ok_or_else(|| format!("{name}: an attribute is not closed"))?;
            if matches!(attr_of(&blank, &toks[open + 1..end - 1]), Attr::Test | Attr::TestLike) {
                testish += 1;
            }
        }
    }
    let mut items = Items::default();
    let mut outside: Vec<(usize, usize)> = Vec::new();
    // Each open brace: whether it is a `mod` block's (module level is inside those only).
    let mut stack: Vec<bool> = Vec::new();
    let mut attrs: Vec<Attr> = Vec::new();
    let mut attrs_from = 0usize;
    let mut k = 0usize;
    let mut tests = 0usize;
    const KEEP_ATTRS: &[&str] = &["pub", "crate", "self", "super", "in", "const", "async", "extern"];
    while k < toks.len() {
        let t = toks[k];
        let module_level = stack.iter().all(|m| *m);
        if punct(k, b'#') && (punct(k + 1, b'[') || (punct(k + 1, b'!') && punct(k + 2, b'['))) {
            let inner = punct(k + 1, b'!');
            let open = if inner { k + 2 } else { k + 1 };
            let end = close_of(&toks, open).ok_or_else(|| format!("{name}: an attribute is not closed"))?;
            if !inner && module_level {
                if attrs.is_empty() {
                    attrs_from = t.start;
                }
                attrs.push(attr_of(&blank, &toks[open + 1..end - 1]));
            }
            k = end;
            continue;
        }
        if module_level
            && t.kind == Kind::Ident
            && text(&t) == "fn"
            && toks.get(k + 1).is_some_and(|n| n.kind == Kind::Ident)
        {
            let fname = text(&toks[k + 1]).to_string();
            let mut j = k + 2;
            let body = loop {
                match toks.get(j).map(|t| t.kind) {
                    None => return Err(format!("{name}: fn {fname} has no body")),
                    Some(Kind::Punct(b'{')) => break j,
                    Some(Kind::Punct(b';')) => return Err(format!("{name}: fn {fname} has no body")),
                    Some(Kind::Punct(b'(' | b'[')) => {
                        j = close_of(&toks, j).ok_or_else(|| format!("{name}: fn {fname}: unbalanced"))?
                    }
                    Some(_) => j += 1,
                }
            };
            let end = close_of(&toks, body).ok_or_else(|| format!("{name}: fn {fname}: unbalanced"))?;
            let from = if attrs.is_empty() { t.start } else { attrs_from };
            let to = toks[end - 1].end;
            let test = attrs.contains(&Attr::Test);
            tests += usize::from(test);
            let idents = toks[k..end].iter().filter(|t| t.kind == Kind::Ident).map(|t| text(t).to_string()).collect();
            items.funcs.push(Func { name: fname, test, from, to, body: body..end, idents });
            outside.push((from, to));
            attrs.clear();
            k = end;
            continue;
        }
        if module_level
            && t.kind == Kind::Ident
            && text(&t) == "mod"
            && toks.get(k + 1).is_some_and(|n| n.kind == Kind::Ident)
        {
            let mname = text(&toks[k + 1]).to_string();
            items.mod_names.push(mname.clone());
            if punct(k + 2, b';') {
                let path = attrs.iter().find_map(|a| if let Attr::Path(p) = a { Some(p.clone()) } else { None });
                if stack.iter().any(|m| *m) {
                    return Err(format!("{name}: mod {mname}; is declared inside an inline module"));
                }
                items.decls.push((mname, path));
                outside.push((if attrs.is_empty() { t.start } else { attrs_from }, toks[k + 2].end));
                attrs.clear();
                k += 3;
                continue;
            }
            if punct(k + 2, b'{') {
                attrs.clear();
                stack.push(true);
                k += 3;
                continue;
            }
        }
        if module_level && t.kind == Kind::Ident && text(&t) == "use" {
            let mut j = k + 1;
            while j < toks.len() && !punct(j, b';') {
                j = if punct(j, b'{') {
                    close_of(&toks, j).ok_or_else(|| format!("{name}: a use item is not closed"))?
                } else {
                    j + 1
                };
            }
            if j >= toks.len() {
                return Err(format!("{name}: a use item has no `;`"));
            }
            // A rename (`use a::b as c;`) makes another name reach `b`: kept as item text.
            if !(k..j).any(|x| is(x, "as")) {
                outside.push((t.start, toks[j].end));
            }
            attrs.clear();
            k = j + 1;
            continue;
        }
        if !(t.kind == Kind::Lit
            || punct(k, b'(')
            || punct(k, b')')
            || (t.kind == Kind::Ident && KEEP_ATTRS.contains(&text(&t))))
        {
            if attrs.contains(&Attr::Test) {
                return Err(format!("{name}: a test attribute is not on a module-level fn"));
            }
            attrs.clear();
        }
        match t.kind {
            Kind::Punct(b'{') => stack.push(false),
            Kind::Punct(b'}') => {
                stack.pop().ok_or_else(|| format!("{name}: unbalanced braces"))?;
            }
            _ => {}
        }
        k += 1;
    }
    if !stack.is_empty() {
        return Err(format!("{name}: unbalanced braces"));
    }
    items.unread_tests = testish.saturating_sub(tests);
    // The item text: what lies outside the functions and the dropped items.
    outside.sort_unstable();
    let mut at = 0usize;
    for &(from, to) in &outside {
        items.item.push_str(&blank[at..from.max(at)]);
        items.item.push('\n');
        at = at.max(to);
    }
    items.item.push_str(&blank[at..]);
    let in_item = |s: usize| !outside.iter().any(|&(f, t)| s >= f && s < t);
    items.item_idents =
        toks.iter().filter(|t| t.kind == Kind::Ident && in_item(t.start)).map(|t| text(t).to_string()).collect();
    items.blank = blank;
    items.toks = toks;
    Ok(items)
}
