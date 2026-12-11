//! `memo-sites` (static; EFFICIENT-BY-CONSTRUCTION pillar 3 "derive once"): a fact derived from
//! stable inputs is a field of the record built once (the locale's [`facts`], the CPU's start-up decision), not a
//! memo added beside a call. A branch that adds one outside a record module fails unless [`LIST`] has its row.
//!
//! What counts, in the library crates' `src/` (not the tool crates [`TOOLS`], not `#[cfg(test)]` modules, not
//! comments):
//! - `type`: a `struct`, `enum`, `union` or `type` whose name ends in `Memo` or `Cache`;
//! - `static`: a `static` whose name has a `MEMO`, `MEMOS`, `CACHE`, `CACHED` or `CACHES` word (`_`-separated);
//! - `once`: a use of `OnceLock`, `OnceCell`, `LazyLock` or `LazyCell` (imports aside), named by the field, `let`
//!   or `static` it declares (`-` when the line declares none);
//! - `raw-item`: a raw locale item read (`.item(Cat::`, `.string(Cat::`, `.item_parsed(`, `.langinfo(`,
//!   `.langinfo_string(`) outside
//!   the locale module: the category views and C interfaces that read items rather than derive facts. The other
//!   crates cannot compile such a read (`Locale::item` is `pub(crate)`); this keeps the `niji` crate honest too.
//!
//! The record modules ([`RECORDS`]) are exempt. [`LIST`] has one line per instance:
//! `file<TAB>kind<TAB>name<TAB>reason`, matched as a multiset on file, kind and name (a moved line keeps its row; a
//! second instance in the same file needs a second row). An instance with no row, or a row with no instance left,
//! is red. The rows in place when the check came read `BASELINE: ...`; a new row says why the fact cannot be a
//! record field (`LOCAL(<reason>)`, developer-flow §19).
//!
//! [`facts`]: ../../crates/core/src/locale/facts.rs

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The allow-list.
pub(crate) const LIST: &str = "bench/waste/memo-sites.tsv";
/// The record modules: a directory (ending in `/`) or a file, repo-relative.
const RECORDS: &[&str] = &["crates/core/src/locale/", "crates/boundary/src/cpu.rs"];
/// Crates whose code never ships in a product.
const TOOLS: &[&str] = &["crates/mathtools/", "crates/spectest/"];

/// One instance: file, kind, name.
type Key = (String, &'static str, String);

/// The code part of `line` (no `//` comment; string contents kept, which is harmless for these words).
fn code(line: &str) -> &str {
    let t = line.trim_start();
    if t.starts_with("//") || t.starts_with("*") || t.starts_with("/*") {
        return "";
    }
    line.find("//").map_or(line, |i| &line[..i])
}

fn ident_at(s: &str) -> &str {
    let end = s.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).unwrap_or(s.len());
    &s[..end]
}

/// The name after one of `words` (each followed by a space) at the start of `c` after visibility.
fn item_name<'a>(c: &'a str, words: &[&str]) -> Option<&'a str> {
    let mut t = c.trim_start();
    if let Some(r) = t.strip_prefix("pub") {
        t = r.trim_start();
        if t.starts_with('(') {
            t = t.get(t.find(')')? + 1..)?.trim_start();
        }
    }
    for w in words {
        if let Some(r) = t.strip_prefix(w).filter(|r| r.starts_with(' ')) {
            let r = r.trim_start();
            let r = r.strip_prefix("mut ").unwrap_or(r).trim_start();
            return Some(ident_at(r)).filter(|n| !n.is_empty());
        }
    }
    None
}

fn has_word(c: &str, w: &str) -> bool {
    let b = c.as_bytes();
    let mut from = 0;
    while let Some(i) = c[from..].find(w) {
        let s = from + i;
        let e = s + w.len();
        let edge = |j: Option<&u8>| j.is_none_or(|&x| !(x.is_ascii_alphanumeric() || x == b'_'));
        if edge(s.checked_sub(1).and_then(|j| b.get(j))) && edge(b.get(e)) {
            return true;
        }
        from = e;
    }
    false
}

/// The instances on one code line of `file` (`in_locale`: the file is in the locale module).
pub(crate) fn instances(c: &str, in_locale: bool) -> Vec<(&'static str, String)> {
    let mut v = Vec::new();
    if let Some(n) = item_name(c, &["struct", "enum", "union", "type"]).filter(|n| n.ends_with("Memo") || n.ends_with("Cache")) {
        v.push(("type", n.to_string()));
    }
    if let Some(n) = item_name(c, &["static"]).filter(|n| n.split('_').any(|w| matches!(w, "MEMO" | "MEMOS" | "CACHE" | "CACHED" | "CACHES"))) {
        v.push(("static", n.to_string()));
    }
    let t = c.trim_start();
    if !t.starts_with("use ") && !t.starts_with("pub use ") && ["OnceLock", "OnceCell", "LazyLock", "LazyCell"].iter().any(|w| has_word(c, w)) {
        let name = if let Some(r) = t.strip_prefix("let ") {
            ident_at(r.trim_start().strip_prefix("mut ").unwrap_or(r.trim_start())).to_string()
        } else if let Some(n) = item_name(c, &["static", "type"]) {
            n.to_string()
        } else {
            let f = ident_at(t.strip_prefix("pub ").unwrap_or(t));
            if !f.is_empty() && t[t.find(f).unwrap_or(0) + f.len()..].trim_start().starts_with(':') { f.to_string() } else { "-".to_string() }
        };
        v.push(("once", name));
    }
    if !in_locale {
        for m in ["item", "string"] {
            let pat = format!(".{m}(");
            let mut from = 0;
            while let Some(i) = c[from..].find(&pat) {
                let rest = &c[from + i + pat.len()..];
                let arg = rest.trim_start();
                let arg = arg.strip_prefix("niji::locale::file::").or_else(|| arg.strip_prefix("niji::locale::")).or_else(|| arg.strip_prefix("file::")).unwrap_or(arg);
                if arg.starts_with("Cat::") {
                    v.push(("raw-item", m.to_string()));
                }
                from += i + pat.len();
            }
        }
        for m in ["item_parsed", "langinfo", "langinfo_string"] {
            let n = c.matches(&format!(".{m}(")).count();
            v.extend(std::iter::repeat_n(("raw-item", m.to_string()), n));
        }
    }
    v
}

/// The instances of one source text.
pub(crate) fn scan(rel: &str, text: &str) -> Vec<Key> {
    let in_locale = rel.starts_with("crates/core/src/locale/");
    let mut out = Vec::new();
    let mut lines = text.lines().peekable();
    while let Some(line) = lines.next() {
        // A `#[cfg(test)]` module ends what ships (test modules sit at the end of a file here).
        if line.trim() == "#[cfg(test)]" && lines.peek().is_some_and(|n| item_name(n, &["mod"]).is_some()) {
            break;
        }
        // Each statement on its own: an item can follow `{` or `;` (a type local to a one-line body).
        for part in code(line).split(['{', ';', '}']) {
            for (kind, name) in instances(part, in_locale) {
                out.push((rel.to_string(), kind, name));
            }
        }
    }
    out
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            walk(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

/// Every instance in the library crates outside the record modules, sorted.
fn found(root: &Path) -> Vec<Key> {
    let mut files = Vec::new();
    let Ok(rd) = std::fs::read_dir(root.join("crates")) else { return Vec::new() };
    for e in rd.flatten() {
        walk(&e.path().join("src"), &mut files);
    }
    let mut out = Vec::new();
    for f in files {
        let rel = f.strip_prefix(root).unwrap_or(&f).to_string_lossy().replace('\\', "/");
        if RECORDS.iter().chain(TOOLS).any(|r| if r.ends_with('/') { rel.starts_with(r) } else { rel == *r }) {
            continue;
        }
        if let Ok(text) = std::fs::read_to_string(&f) {
            out.extend(scan(&rel, &text));
        }
    }
    out.sort();
    out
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
    let list = std::fs::read_to_string(root.join(LIST)).map_err(|e| format!("{LIST}: {e}"))?;
    let bad = problems(&found(root), &list);
    for b in &bad {
        eprintln!("memo-sites: {b}");
    }
    if bad.is_empty() { Ok(()) } else { Err(format!("{} memo-site problem(s)", bad.len())) }
}

/// `cargo xtask memo-sites --list`: the current instances as list rows (reason `BASELINE: ...`), for seeding.
pub(crate) fn print_rows(root: &Path) -> Result<(), String> {
    for (file, kind, name) in found(root) {
        println!("{file}\t{kind}\t{name}\tBASELINE: in place before memo-sites; move it into a record or write its reason");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// No spec clause: each kind is found (also after `{` on a line), comments, imports and test modules are not,
    /// and the list is a multiset.
    #[test]
    fn finds_each_kind() {
        let src = "pub(crate) struct PlanMemo {\n    full: core::cell::OnceCell<u8>,\n}\nstatic NAME_CACHE: u8 = 0;\nstatic MEMORY: u8 = 0;\n// struct OldCache;\nuse std::sync::OnceLock;\nfn f(l: &Locale) {\n    let x = std::cell::OnceCell::new();\n    l.item(Cat::Time, 3); l.item(i); l.langinfo(c, 1);\n}\nfn g() { struct LocalCache; let y: OnceLock<u8> = OnceLock::new(); }\n#[cfg(test)]\nmod tests {\n    struct TestCache;\n}\n";
        let got: Vec<(&str, String)> = scan("crates/x/src/a.rs", src).into_iter().map(|(_, k, n)| (k, n)).collect();
        let want = [("type", "PlanMemo"), ("once", "full"), ("static", "NAME_CACHE"), ("once", "x"), ("raw-item", "item"), ("raw-item", "langinfo"), ("type", "LocalCache"), ("once", "y")];
        assert_eq!(got, want.iter().map(|&(k, n)| (k, n.to_string())).collect::<Vec<_>>());
        assert!(scan("crates/core/src/locale/a.rs", "fn f() { l.item(Cat::Time, 3); }").is_empty());
        let k = |n: &str| ("f".to_string(), "type", n.to_string());
        assert!(problems(&[k("AMemo"), k("AMemo")], "f\ttype\tAMemo\tr\nf\ttype\tAMemo\tr\n").is_empty());
        assert_eq!(problems(&[k("AMemo"), k("AMemo")], "f\ttype\tAMemo\tr\n").len(), 1);
        assert_eq!(problems(&[], "f\ttype\tAMemo\tr\n").len(), 1);
        assert_eq!(problems(&[], "f\ttype\tAMemo\t\n").len(), 1);
    }
}
