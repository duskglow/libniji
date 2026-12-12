//! Products-table tests (D-X.259). A test whose every call reads only the products' symbol tables (`readelf` and
//! `nm` of `target/niji`) and `spec/abi/versions.tsv` is named `*_products_table` ([`MARK`]), and the gate's second
//! pass leaves that name out (`nextest::products_table_term`): that pass changes the test process's libc and heap,
//! not the files those tests read.
//!
//! `products-table` (static check) holds the name to the body both ways, by a scan of the test sources:
//! - a test named `*_products_table` (any test file) calls only the table helpers of the shared products module
//!   ([`TABLE_HELPERS`]) and the assertion macros and string methods of [`MACROS`] and [`METHODS`]: no in-process
//!   libc call, no child but the helpers' own;
//! - a test of an `sNN_*_symbols` file whose calls are all of that kind carries the name, so a new one is marked
//!   by the check rather than by a list;
//! - the helpers, through every function of the module they call, start `readelf` or `nm` and nothing else.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

/// The name ending of a products-table test.
pub const MARK: &str = "_products_table";

/// The shared products module of the test binaries (`mod products;`).
const MODULE: &str = "crates/boundary/tests/products/mod.rs";

/// The functions of [`MODULE`] a products-table test may call: each reads only the products' symbol tables and
/// versions.tsv (`helper_problems` holds their bodies to it).
const TABLE_HELPERS: &[&str] = &[
    "archived",
    "compat_only",
    "dynsym_line",
    "exported",
    "exported_at",
    "loader_owned",
    "math_compat",
    "math_exported",
    "math_family",
    "resolv_only",
];

/// The programs a table helper may start: host tools that read the products' files.
const TABLE_TOOLS: &[&str] = &["nm", "readelf"];

/// The macros a products-table test may use besides the helpers.
const MACROS: &[&str] = &["assert", "assert_eq", "assert_ne", "format"];

/// The methods (`.name(`) a products-table test may call on what the helpers return.
const METHODS: &[&str] = &["contains", "ends_with", "is_empty", "len", "split_whitespace", "starts_with"];

/// Words followed by `(` that are not calls.
const KEYWORDS: &[&str] = &["fn", "for", "if", "in", "let", "match", "return", "while"];

/// A token of Rust source: comments are dropped and a string literal keeps its value.
#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Word(String),
    Str(String),
    Punct(char),
}

/// The tokens of `src`. Approximate where tests never go (no raw identifiers, no nested block comments), exact for
/// what the scan reads: words, punctuation, string literals (plain, byte and raw) and char literals.
fn lex(src: &str) -> Vec<Tok> {
    let mut out = Vec::new();
    let mut it = src.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '/' if it.peek() == Some(&'/') => {
                for d in it.by_ref() {
                    if d == '\n' {
                        break;
                    }
                }
            }
            '/' if it.peek() == Some(&'*') => {
                let mut prev = ' ';
                for d in it.by_ref() {
                    if prev == '*' && d == '/' {
                        break;
                    }
                    prev = d;
                }
            }
            '"' => out.push(Tok::Str(string_body(&mut it))),
            '\'' => skip_char_literal(&mut it),
            c if c.is_alphanumeric() || c == '_' => out.push(word_or_raw(c, &mut it)),
            c if c.is_whitespace() => {}
            c => out.push(Tok::Punct(c)),
        }
    }
    out
}

type Chars<'a> = std::iter::Peekable<std::str::Chars<'a>>;

/// After a `'`: skip a char literal ('x', '\n', '\u{..}'); a lifetime ('a) is left to be read as a word.
fn skip_char_literal(it: &mut Chars<'_>) {
    let mut ahead = it.clone();
    match (ahead.next(), ahead.next()) {
        (Some('\\'), _) => {
            it.next();
            it.next(); // the escaped character, which may be a quote
            let _ = it.by_ref().find(|d| *d == '\'');
        }
        (Some(_), Some('\'')) => {
            it.next();
            it.next();
        }
        _ => {}
    }
}

/// The word starting with `c`, or the string literal it prefixes (`r"..."`, `r#"..."#`, `b"..."`, `br"..."`).
fn word_or_raw(c: char, it: &mut Chars<'_>) -> Tok {
    let mut w = String::from(c);
    while let Some(&d) = it.peek().filter(|d| d.is_alphanumeric() || **d == '_') {
        w.push(d);
        it.next();
    }
    if matches!(w.as_str(), "r" | "br") && matches!(it.peek(), Some('"' | '#')) {
        let mut hashes = 0usize;
        while it.next_if_eq(&'#').is_some() {
            hashes = hashes.saturating_add(1);
        }
        it.next(); // the opening quote
        return Tok::Str(raw_body(it, hashes));
    }
    if w == "b" && it.next_if_eq(&'"').is_some() {
        return Tok::Str(string_body(it));
    }
    Tok::Word(w)
}

/// The rest of a plain string literal after its opening quote (escapes kept as written).
fn string_body(it: &mut Chars<'_>) -> String {
    let mut s = String::new();
    while let Some(d) = it.next() {
        match d {
            '\\' => {
                s.push(d);
                s.extend(it.next());
            }
            '"' => break,
            d => s.push(d),
        }
    }
    s
}

/// The rest of a raw string literal with `hashes` hashes after its opening quote.
fn raw_body(it: &mut Chars<'_>, hashes: usize) -> String {
    let mut s = String::new();
    while let Some(d) = it.next() {
        if d == '"' {
            let mut n = 0usize;
            while n < hashes && it.peek() == Some(&'#') {
                n = n.saturating_add(1);
                it.next();
            }
            if n == hashes {
                break;
            }
            s.push('"');
            s.extend(std::iter::repeat_n('#', n));
        } else {
            s.push(d);
        }
    }
    s
}

/// The tokens from `start` (an opening `{`) through its matching `}`; the index after it.
fn block(toks: &[Tok], start: usize) -> (&[Tok], usize) {
    let mut depth = 0usize;
    for (i, t) in toks.iter().enumerate().skip(start) {
        match t {
            Tok::Punct('{') => depth = depth.saturating_add(1),
            Tok::Punct('}') => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    let end = i.saturating_add(1);
                    return (toks.get(start..end).unwrap_or_default(), end);
                }
            }
            _ => {}
        }
    }
    (toks.get(start..).unwrap_or_default(), toks.len())
}

/// Every function of `toks`: `(name, body, is a #[test])`, nested ones included (each also inside its parent's body).
fn functions(toks: &[Tok]) -> Vec<(String, &[Tok], bool)> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while let Some(t) = toks.get(i) {
        if *t == Tok::Word("fn".into())
            && let Some(Tok::Word(name)) = toks.get(i.saturating_add(1))
            && let Some(open) =
                toks.iter().skip(i).position(|t| matches!(t, Tok::Punct('{' | ';'))).map(|p| p.saturating_add(i))
            && toks.get(open) == Some(&Tok::Punct('{'))
        {
            out.push((name.clone(), block(toks, open).0, is_test(toks, i)));
            i = open; // nested fns are found inside the body
        }
        i = i.saturating_add(1);
    }
    out
}

/// Whether the `fn` at `at` carries `#[test]` among the attributes and qualifiers before it.
fn is_test(toks: &[Tok], at: usize) -> bool {
    // Qualifiers (`pub`, `pub(crate)`, `async`, `unsafe`) and whole attributes, walking back.
    let mut j = at;
    while let Some(k) = j.checked_sub(1) {
        match toks.get(k) {
            Some(Tok::Word(w)) if matches!(w.as_str(), "pub" | "async" | "unsafe" | "const") => j = k,
            Some(Tok::Punct(')')) if k >= 2 && toks.get(k.saturating_sub(2)) == Some(&Tok::Punct('(')) => {
                j = k.saturating_sub(2);
            }
            Some(Tok::Punct(']')) => match attribute(toks, k) {
                Some((_, true)) => return true,
                Some((hash, false)) => j = hash,
                None => return false,
            },
            _ => return false,
        }
    }
    false
}

/// The attribute `#[..]` whose `]` is at `close`: the index of its `#`, and whether it is `#[test]`.
fn attribute(toks: &[Tok], close: usize) -> Option<(usize, bool)> {
    let mut depth = 0usize;
    let mut m = close;
    loop {
        match toks.get(m)? {
            Tok::Punct(']') => depth = depth.saturating_add(1),
            Tok::Punct('[') => depth = depth.saturating_sub(1),
            _ => {}
        }
        if depth == 0 {
            break;
        }
        m = m.checked_sub(1)?;
    }
    let hash = m.checked_sub(1).filter(|h| toks.get(*h) == Some(&Tok::Punct('#')))?;
    let inner = toks.get(m.saturating_add(1)..m.saturating_add(3));
    Some((hash, inner == Some(&[Tok::Word("test".into()), Tok::Punct(']')][..])))
}

/// A call in a body: its path (`a::b::f`), and how it is made.
#[derive(Debug, PartialEq)]
enum Call {
    Plain(String),
    Method(String),
    Macro(String),
}

/// The calls of `body`: a word followed by `(` (after `!` for a macro, which may also open with `[` or `{`).
fn calls(body: &[Tok]) -> Vec<Call> {
    let mut out = Vec::new();
    for (i, t) in body.iter().enumerate() {
        let Tok::Word(w) = t else { continue };
        let next = body.get(i.saturating_add(1));
        if next == Some(&Tok::Punct('!')) && matches!(body.get(i.saturating_add(2)), Some(Tok::Punct('(' | '[' | '{')))
        {
            out.push(Call::Macro(w.clone()));
            continue;
        }
        if next != Some(&Tok::Punct('(')) || KEYWORDS.contains(&w.as_str()) {
            continue;
        }
        let before = i.checked_sub(1).and_then(|k| body.get(k));
        if before == Some(&Tok::Punct('.')) {
            out.push(Call::Method(w.clone()));
            continue;
        }
        // Walk the `a::b::` path back.
        let mut path = vec![w.as_str()];
        let mut k = i;
        while k >= 3
            && body.get(k.saturating_sub(1)) == Some(&Tok::Punct(':'))
            && body.get(k.saturating_sub(2)) == Some(&Tok::Punct(':'))
            && let Some(Tok::Word(seg)) = body.get(k.saturating_sub(3))
        {
            path.insert(0, seg.as_str());
            k = k.saturating_sub(3);
        }
        out.push(Call::Plain(path.join("::")));
    }
    out
}

/// The names a file imports from the products module (`use products::{a, b};`, `use products::a;`).
fn imported(toks: &[Tok]) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for (i, w) in toks.windows(4).enumerate() {
        if w == [Tok::Word("use".into()), Tok::Word("products".into()), Tok::Punct(':'), Tok::Punct(':')] {
            let rest = toks.get(i.saturating_add(4)..).unwrap_or_default();
            for t in rest.iter().take_while(|t| **t != Tok::Punct(';')) {
                if let Tok::Word(n) = t {
                    out.insert(n.clone());
                }
            }
        }
    }
    out
}

/// What makes `body` not a products-table test: its calls outside the table helpers (reached as
/// `products::<helper>` or imported) and the allowed macros and methods, plus "no table helper" when it calls none.
/// Empty: a products-table test.
fn off_table(body: &[Tok], imports: &BTreeSet<String>) -> Vec<String> {
    let mut off = Vec::new();
    let mut helpers = 0usize;
    for c in calls(body) {
        match c {
            Call::Macro(m) if MACROS.contains(&m.as_str()) => {}
            Call::Method(m) if METHODS.contains(&m.as_str()) => {}
            Call::Plain(p) => {
                let helper = p.strip_prefix("products::").or_else(|| imports.contains(&p).then_some(p.as_str()));
                if helper.is_some_and(|h| TABLE_HELPERS.contains(&h)) {
                    helpers = helpers.saturating_add(1);
                } else {
                    off.push(format!("calls `{p}`"));
                }
            }
            Call::Macro(m) => off.push(format!("uses `{m}!`")),
            Call::Method(m) => off.push(format!("calls `.{m}(`")),
        }
    }
    if helpers == 0 {
        off.push("calls no table helper".into());
    }
    off
}

/// Whether `file` (a path relative to the tree) is an `sNN_*_symbols.rs` test file.
fn is_symbols_file(file: &str) -> bool {
    let Some(name) = file.rsplit('/').next() else { return false };
    let b = name.as_bytes();
    file.contains("/tests/")
        && name.ends_with("_symbols.rs")
        && b.first() == Some(&b's')
        && b.get(1..3).is_some_and(|d| d.iter().all(u8::is_ascii_digit))
        && b.get(3) == Some(&b'_')
}

/// The problems of one test file's source `src` (`file` relative to the tree, for the messages).
fn file_problems(file: &str, src: &str) -> Vec<String> {
    let toks = lex(src);
    let imports = imported(&toks);
    let symbols = is_symbols_file(file);
    let mut out = Vec::new();
    for (name, body, test) in functions(&toks) {
        if !test {
            continue;
        }
        let off = off_table(body, &imports);
        match (name.ends_with(MARK), off.is_empty()) {
            (true, false) => {
                out.push(format!("{file}: `{name}` is named `*{MARK}` (pass 1 only, D-X.259) but {}", off.join(", ")))
            }
            (false, true) if symbols => {
                out.push(format!("{file}: `{name}` reads only the products' tables: name it `{name}{MARK}` (D-X.259)"))
            }
            _ => {}
        }
    }
    out
}

/// The problems of the shared products module's source `src`: a table helper missing, or reaching (through the
/// module's functions) a program other than [`TABLE_TOOLS`] or a module outside it.
fn helper_problems(src: &str) -> Vec<String> {
    let toks = lex(src);
    let fns: BTreeMap<String, &[Tok]> = functions(&toks).into_iter().map(|(n, b, _)| (n, b)).collect();
    let mut out = Vec::new();
    for h in TABLE_HELPERS {
        if !fns.contains_key(*h) {
            out.push(format!("{MODULE}: no table helper `{h}`"));
            continue;
        }
        let mut seen = BTreeSet::from([(*h).to_string()]);
        let mut todo = vec![(*h).to_string()];
        while let Some(f) = todo.pop() {
            let Some(body) = fns.get(&f) else { continue };
            for p in calls(body).into_iter().filter_map(|c| if let Call::Plain(p) = c { Some(p) } else { None }) {
                if fns.contains_key(&p) && seen.insert(p.clone()) {
                    todo.push(p);
                } else if p.starts_with("crate::") || p.starts_with("super::") {
                    out.push(format!("{MODULE}: table helper `{h}` reaches `{p}` (through `{f}`)"));
                }
            }
            let started = started(body)
                .into_iter()
                .filter(|t| !matches!(t, Some(Tok::Str(s)) if TABLE_TOOLS.contains(&s.as_str())));
            out.extend(
                started.map(|t| {
                    format!("{MODULE}: table helper `{h}` starts {t:?} (through `{f}`): only {TABLE_TOOLS:?}")
                }),
            );
        }
    }
    out
}

/// The first argument of every `Command::new(` in `body`.
fn started(body: &[Tok]) -> Vec<Option<&Tok>> {
    let new = [Tok::Word("Command".into()), Tok::Punct(':'), Tok::Punct(':'), Tok::Word("new".into())];
    body.windows(4).enumerate().filter(|(_, w)| *w == new).map(|(i, _)| body.get(i.saturating_add(5))).collect()
}

/// Every `.rs` file under `dir`, recursively, sorted.
fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = fs::read_dir(dir) else { return };
    let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
    entries.sort();
    for p in entries {
        if p.is_dir() {
            rust_files(&p, out);
        } else if p.extension().is_some_and(|e| e == "rs") {
            out.push(p);
        }
    }
}

/// The marked tests of the tree: `(file, test)`, for the hand-back's list and the check's floor.
pub fn marked(root: &Path) -> Result<Vec<(String, String)>, String> {
    let mut out = Vec::new();
    for (file, src) in test_sources(root)? {
        for (name, _, test) in functions(&lex(&src)) {
            if test && name.ends_with(MARK) {
                out.push((file.clone(), name));
            }
        }
    }
    Ok(out)
}

/// `(path relative to root, source)` of every test source of the workspace's crates.
fn test_sources(root: &Path) -> Result<Vec<(String, String)>, String> {
    let mut krates: Vec<PathBuf> =
        fs::read_dir(root.join("crates")).map_err(|e| format!("crates: {e}"))?.flatten().map(|e| e.path()).collect();
    krates.sort();
    let mut files = Vec::new();
    for k in krates {
        rust_files(&k.join("tests"), &mut files);
    }
    files
        .into_iter()
        .map(|f| {
            let rel = f.strip_prefix(root).unwrap_or(&f).to_string_lossy().into_owned();
            fs::read_to_string(&f).map(|s| (rel.clone(), s)).map_err(|e| format!("{rel}: {e}"))
        })
        .collect()
}

/// The check: `Err` lists every marked test that is not table-only, every unmarked table-only test of an
/// `sNN_*_symbols` file, and every table helper that starts another program.
pub fn static_check(root: &Path) -> Result<(), String> {
    let module = fs::read_to_string(root.join(MODULE)).map_err(|e| format!("{MODULE}: {e}"))?;
    let mut problems = helper_problems(&module);
    for (file, src) in test_sources(root)? {
        problems.extend(file_problems(&file, &src));
    }
    if marked(root)?.is_empty() {
        problems.push(format!("no test is named `*{MARK}`: the scan read nothing (a changed source form?)"));
    }
    if problems.is_empty() { Ok(()) } else { Err(format!("{} problems:\n{}", problems.len(), problems.join("\n"))) }
}

/// This module's checks of `cargo xtask static` (build.rs collects them; `static_list` sorts them by name).
pub(crate) const STATIC_CHECKS: &[(&str, crate::StaticCheck)] = &[
    ("products-table", static_check),
];

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = "crates/boundary/tests/s10_math_symbols.rs";

    #[test]
    fn a_marked_test_that_calls_libc_or_starts_a_child_is_refused() {
        // no spec clause: gate tooling (D-X.259), not libc behaviour.
        let ok = concat!(
            "use products::{exported, archived};\n#[test]\nfn sym_a_products_table() {\n",
            "    // a comment: fork() \"x(\"\n    exported(\"a\");\n    products::math_family(\"b\");\n",
            "    assert!(products::dynsym_line(\"c\").contains(\" GLOBAL \"));\n}\n",
        );
        assert_eq!(file_problems(FILE, ok), Vec::<String>::new());
        for (body, why) in [
            (
                "exported(\"a\");\n    let _ = std::process::Command::new(\"true\").status();",
                "calls `std::process::Command::new`",
            ),
            ("exported(\"a\");\n    let _ = m::lgamma(1.0);", "calls `m::lgamma`"),
            ("products::compat_versioned(\"a\", \"GLIBC_2.2.5\");", "calls `products::compat_versioned`"),
            ("products::conformance(&[\"s10\"]);", "calls `products::conformance`"),
            ("let n = 1;", "calls no table helper"),
        ] {
            let src = format!(
                "use products::{{exported, archived}};\n#[test]\nfn sym_a_products_table() {{\n    {body}\n}}\n"
            );
            let got = file_problems(FILE, &src);
            assert!(got.len() == 1 && got.iter().all(|p| p.contains(why)), "{body}: {got:?}");
        }
    }

    #[test]
    fn an_unmarked_table_only_test_of_a_symbols_file_must_be_marked() {
        // no spec clause: gate tooling (D-X.259), not libc behaviour.
        let src = "#[test]\n#[cfg_attr(miri, ignore)]\nfn fam_ceil() {\n    products::math_family(\"ceil\");\n}\n\
            fn helper() { products::math_family(\"x\"); }\n";
        assert_eq!(
            file_problems(FILE, src),
            [format!("{FILE}: `fam_ceil` reads only the products' tables: name it `fam_ceil{MARK}` (D-X.259)")]
        );
        assert!(file_problems("crates/boundary/tests/other.rs", src).is_empty(), "only sNN_*_symbols files must mark");
        let mixed =
            "#[test]\nfn fam_ceil() {\n    products::math_family(\"ceil\");\n    assert_eq!(m::ceil(1.5), 2.0);\n}\n";
        assert!(file_problems(FILE, mixed).is_empty(), "a test that also calls in process stays unmarked");
        assert!(
            is_symbols_file(FILE)
                && !is_symbols_file("crates/boundary/tests/s10_math_clauses.rs")
                && !is_symbols_file("crates/x/src/s10_a_symbols.rs")
        );
    }

    #[test]
    fn a_table_helper_starts_readelf_or_nm_only() {
        // no spec clause: gate tooling (D-X.259), not libc behaviour.
        let mut module = String::new();
        for h in TABLE_HELPERS {
            module.push_str(&format!("pub(crate) fn {h}(n: &str) {{ table(n); }}\n"));
        }
        let ok = format!(
            "{module}fn table(n: &str) {{ let _ = Command::new(\"readelf\").arg(n); let _ = Command::new(r\"nm\"); }}\n"
        );
        assert_eq!(helper_problems(&ok), Vec::<String>::new());
        let cc = format!("{module}fn table(n: &str) {{ let _ = Command::new(\"cc\").arg(n); }}\n");
        assert_eq!(helper_problems(&cc).len(), TABLE_HELPERS.len(), "every helper reaches cc through `table`");
        let scratch = format!("{module}fn table(n: &str) {{ crate::scratch::base(); }}\n");
        assert!(helper_problems(&scratch).iter().all(|p| p.contains("reaches `crate::scratch::base`")));
        assert!(helper_problems("fn exported() {}").iter().any(|p| p.contains("no table helper `archived`")));
    }

    #[test]
    fn the_tree_marks_its_products_table_tests() {
        // no spec clause: gate tooling (D-X.259), not libc behaviour.
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().map(Path::to_path_buf).unwrap_or_default();
        assert_eq!(static_check(&root), Ok(()));
    }
}
