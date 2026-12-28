//! `memo-sites` (static, "derive once"): a fact derived from stable inputs is a
//! field of the record built once (the locale's [`facts`], the CPU's start-up decision), not a memo added beside a
//! call. A branch that adds one outside a record module fails unless [`LIST`] has its row.
//!
//! The source is read as Rust tokens ([`crate::rustlex`]), so comments and literals hold no instance, and as parts:
//! the items, statements and fields of a body, ended by `;`, a closed body or a `,` outside `()`, `[]` and `<>`; a
//! `let`, `static` or `type` part ends only at `;` or a closed body. `<` and `>` are counted as a group in the part,
//! except in `->`, `=>`, `<=` and `>=`, so a `<` or `<<` comparison before a `,` (a field of a struct literal, a match
//! arm) joins the next part to its part. What counts, in the library crates' `src/` (not the tool crates [`TOOLS`], not a
//! `#[cfg(test)]` module, not a `use` item):
//! - `type`: a `struct`, `enum`, `union` or `type` whose name ends in `Memo` or `Cache`;
//! - `static`: a `static` whose name has a `MEMO`, `MEMOS`, `CACHE`, `CACHED` or `CACHES` word (`_`-separated);
//! - `once`: a part that names `OnceLock`, `OnceCell`, `LazyLock` or `LazyCell`, named by the field, `let`, `static`
//!   or `type` it declares (`-` when it declares none);
//! - `raw-item`: a raw locale item read (`.item(Cat::`, `.string(Cat::`, `.item_parsed(`, `.langinfo(`,
//!   `.langinfo_string(`, `.langinfo_in(`, `.langinfo_string_in(`) outside the locale module: the category views and C interfaces that read items rather
//!   than derive facts. A read by category and index does not compile outside the locale module (the reads take a
//!   typed key, `locale::key`); this lists where the keyed reads are.
//!
//! The record modules ([`RECORDS`]) are exempt. [`LIST`] has one line per instance:
//! `file<TAB>kind<TAB>name<TAB>reason`, matched as a multiset on file, kind and name (a moved line keeps its row; a
//! second instance in the same file needs a second row). An instance with no row, or a row with no instance left,
//! is red. The rows in place when the check came read `BASELINE: ...`; a new row says why the fact cannot be a
//! record field (`LOCAL(<reason>)`, developer-flow §19).
//!
//! [`facts`]: ../../crates/core/src/locale/facts.rs

use crate::rustlex::{close_of, lex, Kind, Tok};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The allow-list.
pub(crate) const LIST: &str = "bench/waste/memo-sites.tsv";
/// The record modules: a directory (ending in `/`) or a file, repo-relative.
const RECORDS: &[&str] = &["crates/core/src/locale/", "crates/boundary/src/cpu.rs"];
/// Crates whose code never ships in a product.
const TOOLS: &[&str] = &["crates/mathtools/", "crates/spectest/"];
/// The once types.
const ONCE: &[&str] = &["OnceLock", "OnceCell", "LazyLock", "LazyCell"];

/// One instance: file, kind, name.
type Key = (String, &'static str, String);

/// What a part declares, read from its first tokens (attributes and visibility skipped).
#[derive(Debug, PartialEq)]
enum Head<'a> {
    Use,
    /// A `mod` under `#[cfg(test)]`: what it holds does not ship.
    TestMod,
    /// `struct`, `enum`, `union` or `type`, and the name.
    Type(&'a str, &'a str),
    Static(&'a str),
    Let(&'a str),
    /// `name:` (a field of a struct or of a struct literal).
    Field(&'a str),
    Other,
}

/// The head of the part `toks[from..to]` of the comment-blanked source `s`.
fn head<'a>(s: &'a str, toks: &[Tok], from: usize, to: usize) -> Head<'a> {
    let text = |k: usize| toks[..to].get(k).map_or("", |t| &s[t.start..t.end]);
    let ident = |k: usize| toks[..to].get(k).filter(|t| t.kind == Kind::Ident).map(|t| &s[t.start..t.end]);
    let punct = |k: usize, c: u8| toks[..to].get(k).is_some_and(|t| t.kind == Kind::Punct(c));
    let mut k = from;
    let mut test = false;
    while punct(k, b'#') {
        let open = if punct(k + 1, b'!') { k + 2 } else { k + 1 };
        let Some(end) = close_of(toks, open).filter(|_| punct(open, b'[')) else { return Head::Other };
        test |= (open + 1..end - 1).map(text).eq(["cfg", "(", "test", ")"]);
        k = end;
    }
    if ident(k) == Some("pub") {
        k += 1;
        if punct(k, b'(') {
            k = close_of(toks, k).unwrap_or(to);
        }
    }
    let name = |k: usize| ident(k + 1).filter(|&w| w != "mut").or_else(|| ident(k + 2).filter(|_| ident(k + 1) == Some("mut")));
    match ident(k) {
        Some("use") => Head::Use,
        Some("mod") if test => Head::TestMod,
        Some(w @ ("struct" | "enum" | "union" | "type")) => name(k).map_or(Head::Other, |n| Head::Type(w, n)),
        Some("static") => name(k).map_or(Head::Other, Head::Static),
        Some("let") => name(k).map_or(Head::Other, Head::Let),
        Some(n) if punct(k + 1, b':') && !punct(k + 2, b':') => Head::Field(n),
        _ => Head::Other,
    }
}

/// An open group while scanning: `{` (a body, whose parts are read) or `(` / `[`.
struct Frame {
    open: u8,
    /// Inside a `use` tree or a test module.
    skip: bool,
    /// The first token of the body's current part.
    start: usize,
    /// The current part names a once type.
    once: bool,
    /// The `<` of the current part not yet closed by a `>`.
    angle: u32,
}

/// The instances of one source text, in source order. `Err`: it does not lex or its groups do not balance.
#[cfg(test)]
pub(crate) fn scan(rel: &str, src: &str) -> Result<Vec<Key>, String> {
    scan_with(None, rel, src)
}

fn scan_with(path: Option<&Path>, rel: &str, src: &str) -> Result<Vec<Key>, String> {
    let in_locale = rel.starts_with("crates/core/src/locale/");
    let lexed = match path {
        Some(p) => {
            let hit = crate::repo_cache::get_or_init_derived(p, "rustlex", || lex(src).map(std::sync::Arc::new));
            hit.as_ref().as_ref().map(std::sync::Arc::clone)
        }
        None => lex(src).map(std::sync::Arc::new),
    };
    let lexed = lexed.ok_or_else(|| format!("{rel}: cannot lex it (an unterminated comment or literal)"))?;
    let (s, toks) = (lexed.0.as_str(), lexed.1.as_slice());
    let text = |k: usize| toks.get(k).map_or("", |t| &s[t.start..t.end]);
    let punct = |k: usize, c: u8| toks.get(k).is_some_and(|t| t.kind == Kind::Punct(c));
    let mut found: Vec<(usize, &'static str, String)> = Vec::new();
    // Ends the current part of a body at token `to`.
    let finish = |f: &mut Frame, to: usize, found: &mut Vec<(usize, &'static str, String)>| {
        if !f.skip && f.start < to {
            let h = head(&s, &toks, f.start, to);
            match h {
                Head::Type(_, n) if n.ends_with("Memo") || n.ends_with("Cache") => found.push((f.start, "type", n.to_string())),
                Head::Static(n) if n.split('_').any(|w| matches!(w, "MEMO" | "MEMOS" | "CACHE" | "CACHED" | "CACHES")) => found.push((f.start, "static", n.to_string())),
                _ => {}
            }
            if f.once && h != Head::Use {
                let name = match h {
                    Head::Let(n) | Head::Static(n) | Head::Field(n) | Head::Type("type", n) => n,
                    _ => "-",
                };
                found.push((f.start, "once", name.to_string()));
            }
        }
        f.start = to + 1;
        f.once = false;
        f.angle = 0;
    };
    // Token `k` (a `<` or `>`) is part of `<=`, `>=`, `=>` or `->`, not an angle bracket.
    let touches = |a: usize, b: usize| toks.get(a).zip(toks.get(b)).is_some_and(|(a, b)| a.end == b.start);
    let operator = |k: usize| (punct(k + 1, b'=') && touches(k, k + 1)) || (k > 0 && (punct(k - 1, b'=') || punct(k - 1, b'-')) && touches(k - 1, k));
    let mut stack = vec![Frame { open: b'{', skip: false, start: 0, once: false, angle: 0 }];
    for (k, t) in toks.iter().enumerate() {
        let Some(top) = stack.last_mut() else { return Err(format!("{rel}: unbalanced groups")) };
        match t.kind {
            Kind::Punct(c @ (b'{' | b'(' | b'[')) => {
                let skip = top.skip || (c == b'{' && top.open == b'{' && matches!(head(&s, &toks, top.start, k), Head::Use | Head::TestMod));
                stack.push(Frame { open: c, skip, start: k + 1, once: false, angle: 0 });
            }
            Kind::Punct(c @ (b'}' | b')' | b']')) => {
                let want = match c {
                    b'}' => b'{',
                    b')' => b'(',
                    _ => b'[',
                };
                let mut f = stack.pop().filter(|f| f.open == want && !stack.is_empty()).ok_or_else(|| format!("{rel}: unbalanced groups"))?;
                if c == b'}' {
                    finish(&mut f, k, &mut found);
                    // A closed body ends the part it belongs to (an item needs no `;` after it).
                    if let Some(up) = stack.last_mut().filter(|u| u.open == b'{') {
                        finish(up, k, &mut found);
                    }
                }
            }
            Kind::Punct(b'<') if !operator(k) => top.angle += 1,
            Kind::Punct(b'>') if !operator(k) => top.angle = top.angle.saturating_sub(1),
            Kind::Punct(b';') if top.open == b'{' => finish(top, k, &mut found),
            Kind::Punct(b',')
                if top.open == b'{' && top.angle == 0 && !matches!(head(&s, &toks, top.start, k), Head::Let(_) | Head::Static(_) | Head::Type("type", _)) =>
            {
                finish(top, k, &mut found)
            }
            Kind::Ident if top.skip => {}
            Kind::Ident if ONCE.contains(&text(k)) => {
                if let Some(body) = stack.iter_mut().rev().find(|f| f.open == b'{') {
                    body.once = true;
                }
            }
            Kind::Ident if !in_locale && punct(k.wrapping_sub(1), b'.') && punct(k + 1, b'(') => match text(k) {
                m @ ("item" | "string") => {
                    // The argument's path: `Cat::`, `file::Cat::`, `niji::locale::Cat::` or `niji::locale::file::Cat::`.
                    let mut path = Vec::new();
                    let mut j = k + 2;
                    while toks.get(j).is_some_and(|t| t.kind == Kind::Ident) && punct(j + 1, b':') && punct(j + 2, b':') {
                        path.push(text(j));
                        j += 3;
                    }
                    if let Some(i) = path.iter().position(|&p| p == "Cat")
                        && matches!(path[..i], [] | ["file"] | ["niji", "locale"] | ["niji", "locale", "file"])
                    {
                        found.push((k, "raw-item", m.to_string()));
                    }
                }
                m @ ("item_parsed" | "langinfo" | "langinfo_string" | "langinfo_in" | "langinfo_string_in") => found.push((k, "raw-item", m.to_string())),
                _ => {}
            },
            _ => {}
        }
    }
    let [mut file] = <[Frame; 1]>::try_from(stack).map_err(|_| format!("{rel}: unbalanced groups"))?;
    finish(&mut file, toks.len(), &mut found);
    found.sort_by_key(|f| f.0);
    Ok(found.into_iter().map(|(_, kind, name)| (rel.to_string(), kind, name)).collect())
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    crate::repo_cache::walk_ext(dir, &["rs"], out);
}

/// Every instance in the library crates outside the record modules, sorted, and the files that cannot be read.
fn found(root: &Path) -> (Vec<Key>, Vec<String>) {
    let mut files: Vec<PathBuf> = Vec::new();
    let (mut out, mut bad) = (Vec::new(), Vec::new());
    let Some(rd) = crate::repo_cache::read_dir_entries(&root.join("crates")) else {
        return (out, vec!["crates/: cannot read it".to_string()]);
    };
    for (p, _) in rd.iter() {
        walk(&p.join("src"), &mut files);
    }
    for f in files {
        let rel = f.strip_prefix(root).unwrap_or(&f).to_string_lossy().replace('\\', "/");
        if RECORDS.iter().chain(TOOLS).any(|r| if r.ends_with('/') { rel.starts_with(r) } else { rel == *r }) {
            continue;
        }
        match crate::repo_cache::read_to_string(&f).map_err(|e| format!("{rel}: {e}")).and_then(|text| scan_with(Some(&f), &rel, &text)) {
            Ok(keys) => out.extend(keys),
            Err(e) => bad.push(e),
        }
    }
    out.sort();
    (out, bad)
}

/// The list's rows as keys, with the problems of malformed rows.
fn listed(text: &str) -> (Vec<Key>, Vec<String>) {
    let (mut keys, mut bad) = (Vec::new(), Vec::new());
    for (n, line) in text.lines().enumerate() {
        if line.starts_with('#') || line.trim().is_empty() {
            continue;
        }
        let f: Vec<&str> = line.split('\t').collect();
        let kind = f.get(1).and_then(|k| ["type", "static", "once", "raw-item"].into_iter().find(|w| w == k));
        match (f.first(), kind, f.get(2), f.get(3)) {
            (Some(file), Some(kind), Some(name), Some(reason)) if f.len() == 4 && !reason.trim().is_empty() => keys.push((file.to_string(), kind, name.to_string())),
            _ => bad.push(format!("{LIST}:{}: want `file<TAB>type|static|once|raw-item<TAB>name<TAB>reason`", n + 1)),
        }
    }
    (keys, bad)
}

/// The problems: instances without a row, rows without an instance, malformed rows.
pub(crate) fn problems(found: &[Key], list: &str) -> Vec<String> {
    let (rows, mut bad) = listed(list);
    let mut count: BTreeMap<&Key, i64> = BTreeMap::new();
    for k in found {
        *count.entry(k).or_default() += 1;
    }
    for k in &rows {
        *count.entry(k).or_default() -= 1;
    }
    for ((file, kind, name), n) in count {
        if n > 0 {
            bad.push(format!("{file}: {n} new {kind} `{name}` outside a record module: derive the fact once, as a field of the record its inputs belong to (the locale's `facts`, the CPU's start-up decision); a truly local one needs a row in {LIST} with its reason (LOCAL(<reason>))"));
        } else if n < 0 {
            bad.push(format!("{file}: {LIST} lists {} {kind} `{name}` that the source no longer has: remove the row", -n));
        }
    }
    bad
}

pub(crate) fn check(root: &Path) -> Result<(), String> {
    let list = crate::repo_cache::read_to_string(&root.join(LIST)).map_err(|e| format!("{LIST}: {e}"))?;
    let (keys, mut bad) = found(root);
    bad.extend(problems(&keys, &list));
    for b in &bad {
        eprintln!("memo-sites: {b}");
    }
    if bad.is_empty() { Ok(()) } else { Err(format!("{} memo-site problem(s)", bad.len())) }
}

/// `cargo xtask memo-sites --list`: the current instances as list rows (reason `BASELINE: ...`), for seeding.
pub(crate) fn print_rows(root: &Path) -> Result<(), String> {
    let (keys, bad) = found(root);
    for (file, kind, name) in keys {
        println!("{file}\t{kind}\t{name}\tBASELINE: in place before memo-sites; move it into a record or write its reason");
    }
    for b in &bad {
        eprintln!("memo-sites: {b}");
    }
    if bad.is_empty() { Ok(()) } else { Err(format!("{} file(s) not read", bad.len())) }
}

/// This module's checks of `cargo xtask static` (build.rs collects them; `static_list` sorts them by name).
pub(crate) const STATIC_CHECKS: &[(&str, crate::StaticCheck)] = &[
    ("memo-sites", check),
];

#[cfg(test)]
mod tests {
    use super::*;

    /// No spec clause: each kind is found (also after `{` on a line), each once named by what it declares (a
    /// struct literal's second field; an array type's `;` ends nothing); comments, literals, imports (grouped too)
    /// and test modules are not; the list is a multiset.
    #[test]
    fn finds_each_kind() {
        let src = "pub(crate) struct PlanMemo {\n    full: core::cell::OnceCell<u8>,\n}\nstatic NAME_CACHE: u8 = 0;\nstatic MEMORY: u8 = 0;\n// struct OldCache;\n/* struct OldMemo;\n static OLD_CACHE: u8 = 0; */\nuse std::sync::OnceLock;\nuse core::cell::{Cell, OnceCell};\npub use a::{b::{LazyLock}, c};\nfn f(l: &Locale) {\n    let x = std::cell::OnceCell::new();\n    l.item(Cat::Time, 3); l.item(i); l.langinfo(c, 1); let s = \"OnceCell; struct SCache\";\n}\nfn g() { struct LocalCache; let y: OnceLock<u8> = OnceLock::new(); }\nstatic W: OnceLock<[u64; 5]> = OnceLock::new();\nfn h() { let e = LazyEnv { errno_at_entry: errno::get(), full: OnceCell::new() }; }\n#[cfg(test)]\nmod tests {\n    struct TestCache;\n}\nstruct AfterCache;\n";
        let got: Vec<(&str, String)> = scan("crates/x/src/a.rs", src).unwrap().into_iter().map(|(_, k, n)| (k, n)).collect();
        let want = [("type", "PlanMemo"), ("once", "full"), ("static", "NAME_CACHE"), ("once", "x"), ("raw-item", "item"), ("raw-item", "langinfo"), ("type", "LocalCache"), ("once", "y"), ("once", "W"), ("once", "full"), ("type", "AfterCache")];
        assert_eq!(got, want.iter().map(|&(k, n)| (k, n.to_string())).collect::<Vec<_>>());
        // A `,` inside `<>` ends no part; nor does one in a `let`, `static` or `type` part (a closure's); the `>` of
        // `->` and the `<` of `<=` are no brackets; a part's count ends with it.
        let cases: &[(&str, &[&str])] = &[
            ("static M: OnceLock<HashMap<K, V>> = OnceLock::new();", &["M"]),
            ("fn c() { let c: OnceCell<Result<u8, E>> = OnceCell::new(); }", &["c"]),
            ("struct L { a: u8, l: LazyLock<Mutex<HashMap<K, V>>>, b: OnceCell<u8> }", &["l", "b"]),
            ("struct T { m: HashMap<K, OnceCell<V>>, n: HashMap<fn() -> u8, OnceCell<u8>> }", &["m", "n"]),
            ("fn k() { let f = |a, b| OnceCell::<u8>::new(); }", &["f"]),
            ("fn m(x: u8, y: u8) { let s = S { lo: x <= y, hi: OnceCell::new() }; }", &["hi"]),
            ("fn r(x: u8, y: u8) { let v = S { a: if x < y { 1 } else { 2 }, b: OnceCell::new() }; }", &["b"]),
        ];
        for (src, want) in cases {
            let got: Vec<(&str, String)> = scan("crates/x/src/a.rs", src).unwrap().into_iter().map(|(_, k, n)| (k, n)).collect();
            assert_eq!(got, want.iter().map(|&n| ("once", n.to_string())).collect::<Vec<_>>(), "{src}");
        }
        assert!(scan("crates/core/src/locale/a.rs", "fn f() { l.item(Cat::Time, 3); }").unwrap().is_empty());
        assert!(scan("f", "fn f() { ( } )").is_err());
        assert!(scan("f", "/* open").is_err());
        let k = |n: &str| ("f".to_string(), "type", n.to_string());
        assert!(problems(&[k("AMemo"), k("AMemo")], "f\ttype\tAMemo\tr\nf\ttype\tAMemo\tr\n").is_empty());
        assert_eq!(problems(&[k("AMemo"), k("AMemo")], "f\ttype\tAMemo\tr\n").len(), 1);
        assert_eq!(problems(&[], "f\ttype\tAMemo\tr\n").len(), 1);
        assert_eq!(problems(&[], "f\ttype\tAMemo\t\n").len(), 1);
    }

    /// No spec clause: a file the scan cannot read is a problem, not a file without instances.
    #[test]
    fn an_unread_file_is_a_problem() {
        let root = std::env::temp_dir().join(format!("xtask-memo-sites-{}", std::process::id()));
        let src = root.join("crates/x/src");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("a.rs"), "struct ACache; /* open").unwrap();
        std::fs::write(src.join("b.rs"), "struct BCache;").unwrap();
        let (keys, bad) = found(&root);
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(keys, [("crates/x/src/b.rs".to_string(), "type", "BCache".to_string())]);
        assert_eq!(bad.len(), 1, "{bad:?}");
    }
}
