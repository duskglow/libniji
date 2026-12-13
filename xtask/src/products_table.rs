//! Products-table tests (D-X.259). A test whose every call reads only the products' symbol tables (`readelf` and
//! `nm` of `target/niji`) and `spec/abi/versions.tsv` is named `*_products_table` ([`MARK`]), and the gate's second
//! pass leaves that name out (`nextest::products_table_term`): that pass changes the test process's libc and heap,
//! not the files those tests read.
//!
//! `products-table` (static check) holds the name to the body both ways, by a scan of the test sources on the shared
//! splitter ([`crate::rustitems::split`]; a file it refuses fails the check, and so does a test it cannot read, such
//! as a macro-made one, in a file whose text holds the mark):
//! - a test named `*_products_table` (any test file) calls only the table helpers of the shared products module
//!   ([`TABLE_HELPERS`]) and the assertion macros and string methods of [`MACROS`] and [`METHODS`]: no in-process
//!   libc call, no child but the helpers' own;
//! - a test of an `sNN_*_symbols` file whose calls are all of that kind carries the name, so a new one is marked
//!   by the check rather than by a list;
//! - the helpers, through every function of the module they call, start `readelf` or `nm` and nothing else.

use crate::rustitems::{Items, split};
use crate::rustlex::Kind;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::ops::Range;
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

/// The value of a plain or raw string literal (`"x"`, `r"x"`, `r#"x"#`); `None` for any other token text.
fn str_value(text: &str) -> Option<&str> {
    text.strip_prefix('r').map_or(text, |r| r.trim_matches('#')).strip_prefix('"')?.strip_suffix('"')
}

/// A call in a body: its path (`a::b::f`), and how it is made.
#[derive(Debug, PartialEq)]
enum Call {
    Plain(String),
    Method(String),
    Macro(String),
}

/// The calls of the tokens `body` of `items`: an identifier followed by `(` (after `!` for a macro, which may also
/// open with `[` or `{`).
fn calls(items: &Items, body: Range<usize>) -> Vec<Call> {
    let toks = &items.toks[body];
    let punct = |k: usize, c: u8| toks.get(k).is_some_and(|t| t.kind == Kind::Punct(c));
    let ident = |k: usize| toks.get(k).filter(|t| t.kind == Kind::Ident).map(|t| items.text(t));
    let mut out = Vec::new();
    for (i, t) in toks.iter().enumerate() {
        if t.kind != Kind::Ident {
            continue;
        }
        let w = items.text(t);
        if punct(i + 1, b'!') && (punct(i + 2, b'(') || punct(i + 2, b'[') || punct(i + 2, b'{')) {
            out.push(Call::Macro(w.to_string()));
            continue;
        }
        if !punct(i + 1, b'(') || KEYWORDS.contains(&w) {
            continue;
        }
        if i > 0 && punct(i - 1, b'.') {
            out.push(Call::Method(w.to_string()));
            continue;
        }
        // Walk the `a::b::` path back.
        let mut path = vec![w];
        let mut k = i;
        while k >= 3
            && punct(k - 1, b':')
            && punct(k - 2, b':')
            && let Some(seg) = ident(k - 3)
        {
            path.insert(0, seg);
            k -= 3;
        }
        out.push(Call::Plain(path.join("::")));
    }
    out
}

/// The names a file imports from the products module under their own name (`use products::{a, b};`,
/// `use products::a;`); a renamed import (`a as b`) adds neither name, so a call through it is not a helper's.
fn imported(items: &Items) -> BTreeSet<String> {
    let toks = &items.toks;
    let is = |k: usize, s: &str| toks.get(k).is_some_and(|t| t.kind == Kind::Ident && items.text(t) == s);
    let punct = |k: usize, c: u8| toks.get(k).is_some_and(|t| t.kind == Kind::Punct(c));
    let mut out = BTreeSet::new();
    for i in 0..toks.len() {
        if !(is(i, "use") && is(i + 1, "products") && punct(i + 2, b':') && punct(i + 3, b':')) {
            continue;
        }
        let mut k = i + 4;
        while k < toks.len() && !punct(k, b';') {
            if toks[k].kind == Kind::Ident && !is(k, "as") && !is(k + 1, "as") && !is(k.wrapping_sub(1), "as") {
                out.insert(items.text(&toks[k]).to_string());
            }
            k += 1;
        }
    }
    out
}

/// What makes the body `body` of `items` not a products-table test: its calls outside the table helpers (reached as
/// `products::<helper>` or imported) and the allowed macros and methods, plus "no table helper" when it calls none.
/// Empty: a products-table test.
fn off_table(items: &Items, body: Range<usize>, imports: &BTreeSet<String>) -> Vec<String> {
    let mut off = Vec::new();
    let mut helpers = 0usize;
    for c in calls(items, body) {
        match c {
            Call::Macro(m) if MACROS.contains(&m.as_str()) => {}
            Call::Method(m) if METHODS.contains(&m.as_str()) => {}
            Call::Plain(p) => {
                let helper = p.strip_prefix("products::").or_else(|| imports.contains(&p).then_some(p.as_str()));
                if helper.is_some_and(|h| TABLE_HELPERS.contains(&h)) {
                    helpers += 1;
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

/// The problems of one test file's source `src` (`file` relative to the tree, for the messages), and how many of
/// its tests carry the mark. A file the split refuses is a problem: the scan cannot vouch for its tests.
fn file_problems(file: &str, src: &str) -> (Vec<String>, usize) {
    let items = match split(file, src) {
        Ok(items) => items,
        Err(e) => return (vec![format!("{e}: the products-table scan cannot read it (D-X.259)")], 0),
    };
    let imports = imported(&items);
    let symbols = is_symbols_file(file);
    let mut out = Vec::new();
    // A test the split cannot name (made by a macro, say) cannot be vouched for: none may share a file with the mark.
    // Elsewhere it carries no mark, so it runs in both passes.
    if items.unread_tests > 0 && src.contains(MARK) {
        out.push(format!(
            "{file}: {} test-making attributes the products-table scan cannot read, in a file naming `*{MARK}` \
             (D-X.259): use plain `#[test] fn`s there",
            items.unread_tests
        ));
    }
    let mut marked = 0usize;
    for f in items.funcs.iter().filter(|f| f.test) {
        let name = &f.name;
        let off = off_table(&items, f.body.clone(), &imports);
        marked += usize::from(name.ends_with(MARK));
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
    (out, marked)
}

/// The problems of the shared products module's source `src`: a table helper missing, or reaching (through the
/// module's functions) a program other than [`TABLE_TOOLS`] or a module outside it.
fn helper_problems(src: &str) -> Vec<String> {
    let items = match split(MODULE, src) {
        Ok(items) => items,
        Err(e) => return vec![format!("{e}: the products-table scan cannot read it (D-X.259)")],
    };
    let fns: BTreeMap<&str, Range<usize>> = items.funcs.iter().map(|f| (f.name.as_str(), f.body.clone())).collect();
    let mut out = Vec::new();
    for h in TABLE_HELPERS {
        if !fns.contains_key(h) {
            out.push(format!("{MODULE}: no table helper `{h}`"));
            continue;
        }
        let mut seen = BTreeSet::from([(*h).to_string()]);
        let mut todo = vec![(*h).to_string()];
        while let Some(f) = todo.pop() {
            let Some(body) = fns.get(f.as_str()) else { continue };
            for p in calls(&items, body.clone())
                .into_iter()
                .filter_map(|c| if let Call::Plain(p) = c { Some(p) } else { None })
            {
                if fns.contains_key(p.as_str()) && seen.insert(p.clone()) {
                    todo.push(p);
                } else if p.starts_with("crate::") || p.starts_with("super::") {
                    out.push(format!("{MODULE}: table helper `{h}` reaches `{p}` (through `{f}`)"));
                }
            }
            for arg in started(&items, body.clone()) {
                if !arg.and_then(str_value).is_some_and(|s| TABLE_TOOLS.contains(&s)) {
                    let what = arg.unwrap_or("nothing readable");
                    out.push(format!(
                        "{MODULE}: table helper `{h}` starts {what} (through `{f}`): only {TABLE_TOOLS:?}"
                    ));
                }
            }
        }
    }
    out
}

/// The text of the first argument of every `Command::new(` in the tokens `body` of `items`.
fn started(items: &Items, body: Range<usize>) -> Vec<Option<&str>> {
    let toks = &items.toks[body];
    let is = |k: usize, s: &str| toks.get(k).is_some_and(|t| t.kind == Kind::Ident && items.text(t) == s);
    let punct = |k: usize, c: u8| toks.get(k).is_some_and(|t| t.kind == Kind::Punct(c));
    (0..toks.len())
        .filter(|&i| is(i, "Command") && punct(i + 1, b':') && punct(i + 2, b':') && is(i + 3, "new"))
        .map(|i| toks.get(i + 5).map(|t| items.text(t)))
        .collect()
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
    let mut marked = 0usize;
    // Only a file whose text holds the mark can name a test with it; symbols files are read for unmarked ones.
    for (file, src) in test_sources(root)?.into_iter().filter(|(f, s)| s.contains(MARK) || is_symbols_file(f)) {
        let (p, m) = file_problems(&file, &src);
        problems.extend(p);
        marked += m;
    }
    if marked == 0 {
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
        assert_eq!(file_problems(FILE, ok).0, Vec::<String>::new());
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
            let got = file_problems(FILE, &src).0;
            assert!(got.len() == 1 && got.iter().all(|p| p.contains(why)), "{body}: {got:?}");
        }
        // A renamed import is not a helper: `exported` here is `conformance`.
        let renamed =
            "use products::{conformance as exported};\n#[test]\nfn sym_a_products_table() {\n    exported(\"a\");\n}\n";
        let got = file_problems(FILE, renamed).0;
        assert!(got.len() == 1 && got[0].contains("calls `exported`"), "{got:?}");
    }

    #[test]
    fn raw_identifiers_and_nested_comments_hide_no_later_test() {
        // no spec clause: gate tooling (D-X.259), not libc behaviour.
        let src = concat!(
            "#[test]\nfn sym_a_products_table() {\n    let r#type = products::exported(\"a\");\n",
            "    let _ = std::process::Command::new(\"cc\").status();\n}\n",
            "/* outer /* inner */ } still a comment */\n",
            "#[test]\nfn sym_b_products_table() {\n    products::exported(\"b\");\n",
            "    let s = r#\"}\"#; m::lgamma(1.0);\n}\n",
            "#[test]\nfn sym_c() {\n    products::exported(\"c\");\n}\n",
        );
        let (got, marked) = file_problems(FILE, src);
        assert_eq!(marked, 2, "{got:?}");
        assert_eq!(got.len(), 3, "{got:?}");
        assert!(got[0].contains("`sym_a_products_table`") && got[0].contains("calls `std::process::Command::new`"));
        assert!(got[1].contains("`sym_b_products_table`") && got[1].contains("calls `m::lgamma`"));
        assert!(got[2].contains("`sym_c` reads only the products' tables"));
        // Input the lexer refuses fails the check rather than being skipped.
        let open = "#[test]\nfn sym_a_products_table() {\n    products::exported(\"a\");\n}\n/* unterminated";
        let (got, marked) = file_problems(FILE, open);
        assert!(marked == 0 && got.len() == 1 && got[0].contains("cannot lex it"), "{got:?}");
        assert!(helper_problems("fn exported() { \"open }").iter().any(|p| p.contains("cannot lex it")));
        // A macro-made test hides its name and body: only a file without the mark may hold one.
        let made = "macro_rules! t { ($n:ident) => { #[test] fn $n() { m::lgamma(1.0); } }; }\nt!(sym_d);\n";
        assert_eq!(file_problems(FILE, made), (Vec::new(), 0));
        let (got, _) = file_problems(FILE, &format!("{made}t!(sym_e{MARK});\n"));
        assert!(got.len() == 1 && got[0].contains("cannot read"), "{got:?}");
    }

    #[test]
    fn an_unmarked_table_only_test_of_a_symbols_file_must_be_marked() {
        // no spec clause: gate tooling (D-X.259), not libc behaviour.
        let src = "#[test]\n#[cfg_attr(miri, ignore)]\nfn fam_ceil() {\n    products::math_family(\"ceil\");\n}\n\
            fn helper() { products::math_family(\"x\"); }\n";
        assert_eq!(
            file_problems(FILE, src).0,
            [format!("{FILE}: `fam_ceil` reads only the products' tables: name it `fam_ceil{MARK}` (D-X.259)")]
        );
        assert!(
            file_problems("crates/boundary/tests/other.rs", src).0.is_empty(),
            "only sNN_*_symbols files must mark"
        );
        let mixed =
            "#[test]\nfn fam_ceil() {\n    products::math_family(\"ceil\");\n    assert_eq!(m::ceil(1.5), 2.0);\n}\n";
        assert!(file_problems(FILE, mixed).0.is_empty(), "a test that also calls in process stays unmarked");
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
