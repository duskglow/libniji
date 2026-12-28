//! The part of xtask that decides what the products are, for the product cache's key (D-X.1006).
//!
//! The key takes the sources of the modules `cargo xtask so` can run, not the whole binary, so an edit to a test, a
//! static check or a report keeps it. The modules are found from the source itself: `build.rs` runs [`closure`] and
//! [`key_lines`] on the files it compiles into this binary and bakes the lines in (`so_cache` takes them), so the
//! lines are always those of the code that runs, never of a tree edited since the binary was built. [`deps`] adds
//! the crates the binary links, and [`Key::watch`] is what `build.rs` declares to cargo so that it reruns on any
//! edit to a file of the key.
//!
//! [`closure`] starts from the `so` arm of `main.rs`'s dispatch and the crate-root functions of [`ROOT_FNS`], and
//! follows every path to another module: `crate::<m>` (`use crate::{a, b::c}` too), a `super::` chain that leaves
//! the module's family (`src/<m>.rs` and every file below `src/<m>/`), a bare `<m>::` in `main.rs`, and the
//! crate-root items those name (`crate::run`). A module is taken whole, every file of its family but the ones
//! declared only under `#[cfg(test)]`, and so is a module that implements something for a type of a taken module it
//! names (an `impl` elsewhere changes what the taken code does). Test-only items (`#[cfg(test)]` on a `mod`, `fn`,
//! `use`, `impl`, `const`, `static`, `struct`, `enum`, `trait` or `type`) are no path. A file a taken file includes
//! by literal path (`include_str!("x.tsv")`, the macro named plain or by `std::`, `core::`, `::std::` or
//! `::core::`) is taken too; the generated includes (`$OUT_DIR`) are written by `build.rs`, which is taken.
//! Whatever the scan cannot follow (a glob of the crate root, an unknown crate-root name, an unlexable file, no `so`
//! arm, an include macro named by any other path, a `use` that imports an include macro, renamed or not) is an error
//! and the build fails: never a silent skip.
//!
//! [`MODULES`] is the reviewed copy of the closure: a test fails when they differ, so a new path from the product
//! build into a module shows in review, and a dropped one too.
// The binary only bakes in what build.rs computes with this module; the tests run it.
#![cfg_attr(not(test), allow(dead_code))]

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use crate::rustlex::{self, Kind, Tok};

/// The modules the product build runs (the closure [`closure`] finds), reviewed.
pub(crate) const MODULES: &[&str] = &[
    "abi",
    "align",
    "arsplit",
    "benchstage",
    "binbudget",
    "bins",
    "cetnote",
    "changed",
    "charmaps",
    "classed",
    "coldbss",
    "compat",
    "compat_objects",
    "copies",
    "differences",
    "empty_versions",
    "gotdata",
    "gotrelax",
    "headers",
    "hotlists",
    "hottext",
    "import",
    "jcc",
    "kernel_index",
    "labnames",
    "layout",
    "layout_verdict",
    "libmvec",
    "locale_probe",
    "locales",
    "math",
    "native",
    "native_examples",
    "partial_write",
    "placeholders",
    "product_modes",
    "provenance",
    "records",
    "remap",
    "repo_cache",
    "safe_statics",
    "sha256",
    "skip_line",
    "so",
    "so_cache",
    "spec",
    "startup_ro",
    "steptime",
    "trace",
    "tracedset",
    "unicode",
];
/// The crate-root functions the product build runs besides the dispatch: `root` resolves the tree.
pub(crate) const ROOT_FNS: &[&str] = &["root"];
/// The first line of the `so` arm of `main.rs`'s dispatch; the arm runs to the next arm or the dispatch's end.
const SO_ARM: &str = "        \"so\" =>";
const ARM_INDENT: &str = "        ";
const DISPATCH_CLOSE: &str = "    };";
/// The item keywords a `#[cfg(test)]` drops (with what follows up to its `;` or its body).
const TEST_ITEMS: &[&str] = &["mod", "fn", "use", "impl", "const", "static", "struct", "enum", "trait", "type"];
/// The keywords that open a crate-root item [`closure`] can take by name.
const ROOT_ITEMS: &[&str] = &["fn", "const", "static", "struct", "enum", "trait", "type"];

/// What the product build runs: the modules, the files (relative to `xtask/`, `/`-separated, taken whole) and the
/// parts of `main.rs` (name, text).
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Closure {
    pub(crate) modules: BTreeSet<String>,
    pub(crate) files: BTreeSet<String>,
    pub(crate) root_parts: BTreeMap<String, String>,
    /// For each module and crate-root part: what named it first (a module, a `main.rs:` part, or `impl` for a join).
    pub(crate) why: BTreeMap<String, String>,
}

/// One lexed file: its comment-blanked text and its tokens outside test-only items.
struct Lexed {
    text: String,
    toks: Vec<Tok>,
}

impl Lexed {
    fn of(name: &str, src: &str) -> Result<Lexed, String> {
        let (text, toks) = rustlex::lex(src).ok_or_else(|| format!("{name}: does not lex"))?;
        let drop = test_items(&text, &toks);
        let toks = toks.into_iter().filter(|t| !drop.iter().any(|(a, b)| t.start >= *a && t.start < *b)).collect();
        Ok(Lexed { text, toks })
    }
    fn s(&self, i: usize) -> &str {
        self.toks.get(i).map_or("", |t| &self.text[t.start..t.end])
    }
    fn is_path_sep(&self, i: usize) -> bool {
        self.s(i) == ":" && self.s(i + 1) == ":"
    }
    /// The 1-based line of token `i`.
    fn line_of(&self, i: usize) -> usize {
        self.text[..self.toks[i].start].matches('\n').count() + 1
    }
}

fn tok_str<'a>(text: &'a str, toks: &[Tok], i: usize) -> &'a str {
    toks.get(i).map_or("", |t| &text[t.start..t.end])
}

/// The index past the `#[cfg(test)]` at `i`, if one starts there.
fn cfg_test_at(text: &str, toks: &[Tok], i: usize) -> Option<usize> {
    let want = ["#", "[", "cfg", "(", "test", ")", "]"];
    want.iter().enumerate().all(|(k, w)| tok_str(text, toks, i + k) == *w).then_some(i + want.len())
}

/// The index past the item whose keyword is at `k`: its `;` or the group of its first `{` (a `(` or `[` group on
/// the way is passed whole).
fn item_end(text: &str, toks: &[Tok], mut k: usize) -> usize {
    while k < toks.len() {
        match tok_str(text, toks, k) {
            ";" => return k + 1,
            "{" => return rustlex::close_of(toks, k).unwrap_or(toks.len()),
            "(" | "[" => k = rustlex::close_of(toks, k).unwrap_or(toks.len()),
            _ => k += 1,
        }
    }
    k
}

/// After the attributes and visibility that follow `j`: the index of the item keyword, and a `#[path = "..."]` value.
fn after_attrs(text: &str, toks: &[Tok], mut j: usize) -> (usize, Option<String>) {
    let mut path = None;
    while tok_str(text, toks, j) == "#" && tok_str(text, toks, j + 1) == "[" {
        if tok_str(text, toks, j + 2) == "path" && tok_str(text, toks, j + 3) == "=" {
            path = Some(tok_str(text, toks, j + 4).trim_matches('"').to_string());
        }
        j = rustlex::close_of(toks, j + 1).unwrap_or(toks.len());
    }
    if tok_str(text, toks, j) == "pub" {
        j += 1;
        if tok_str(text, toks, j) == "(" {
            j = rustlex::close_of(toks, j).unwrap_or(toks.len());
        }
    }
    (j, path)
}

/// The byte ranges of the test-only items of a file.
fn test_items(text: &str, toks: &[Tok]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < toks.len() {
        if let Some(j) = cfg_test_at(text, toks, i) {
            let (k, _) = after_attrs(text, toks, j);
            if TEST_ITEMS.contains(&tok_str(text, toks, k)) {
                let end = item_end(text, toks, k);
                out.push((toks[i].start, toks.get(end).map_or(text.len(), |t| t.start)));
                i = end;
                continue;
            }
        }
        i += 1;
    }
    out
}

/// The files (relative to `src`) that `mod <name>;` declarations under `#[cfg(test)]` in `file` name, each with the
/// directory its own children would live in.
fn test_files(file: &str, src: &str) -> Result<Vec<(String, String)>, String> {
    let (text, toks) = rustlex::lex(src).ok_or_else(|| format!("{file}: does not lex"))?;
    let dir = file.rsplit_once('/').map_or("", |(d, _)| d);
    let children = if file.ends_with("/mod.rs") { dir.to_string() } else { file.trim_end_matches(".rs").to_string() };
    let join = |a: &str, b: &str| if a.is_empty() { b.to_string() } else { format!("{a}/{b}") };
    let mut out = Vec::new();
    for i in 0..toks.len() {
        let Some(j) = cfg_test_at(&text, &toks, i) else { continue };
        let (k, path) = after_attrs(&text, &toks, j);
        if tok_str(&text, &toks, k) != "mod" || tok_str(&text, &toks, k + 2) != ";" {
            continue;
        }
        let name = tok_str(&text, &toks, k + 1);
        let f = match path {
            Some(p) => normal(&join(dir, &p)),
            None => join(&children, &format!("{name}.rs")),
        };
        out.push((f.clone(), f.trim_end_matches(".rs").trim_end_matches("/mod").to_string()));
        out.push((join(&children, &format!("{name}/mod.rs")), join(&children, name)));
    }
    Ok(out)
}

/// `a/b/../c` as `a/c`; a `..` past the start is kept (`src/../../crates/x.rs` is `../crates/x.rs`).
fn normal(p: &str) -> String {
    let mut v: Vec<&str> = Vec::new();
    for c in p.split('/') {
        match c {
            "." | "" => {}
            ".." if v.last().is_some_and(|l| *l != "..") => {
                v.pop();
            }
            c => v.push(c),
        }
    }
    v.join("/")
}

fn walk(dir: &Path, rel: &str, out: &mut Vec<String>) -> Result<(), String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    for n in names {
        let p = dir.join(&n);
        let r = if rel.is_empty() { n.clone() } else { format!("{rel}/{n}") };
        if p.is_dir() {
            walk(&p, &r, out)?;
        } else {
            out.push(r);
        }
    }
    Ok(())
}

/// Every module's family (files relative to `src`), the test-only files left out.
fn families(src: &Path) -> Result<BTreeMap<String, Vec<String>>, String> {
    let mut all = Vec::new();
    walk(src, "", &mut all)?;
    let mut fams: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for f in &all {
        let m = f.split('/').next().unwrap_or("").trim_end_matches(".rs");
        if f == "main.rs" || (!f.contains('/') && !f.ends_with(".rs")) {
            continue;
        }
        fams.entry(m.to_string()).or_default().push(f.clone());
    }
    let mut tests = Vec::new();
    for f in all.iter().filter(|f| f.ends_with(".rs")) {
        let t = fs::read_to_string(src.join(f)).map_err(|e| format!("src/{f}: {e}"))?;
        tests.extend(test_files(f, &t)?);
    }
    for files in fams.values_mut() {
        files.retain(|f| !tests.iter().any(|(file, dir)| f == file || f.starts_with(&format!("{dir}/"))));
    }
    Ok(fams)
}

/// The module depth of a file of a family by its place: `m.rs` and `m/mod.rs` 1, `m/c.rs` 2.
fn depth(file: &str) -> usize {
    let n = file.split('/').count();
    if file.ends_with("/mod.rs") { n - 1 } else { n }
}

/// What one token stream names: modules and crate-root names (`*` for a glob), and literal includes.
#[derive(Default)]
struct Names {
    mods: BTreeSet<String>,
    root: BTreeSet<String>,
    includes: BTreeSet<String>,
    /// Where (`<file>:<line>`, the file named by the caller) the includes the scan cannot follow ([`Include::Other`]).
    unfollowed: Vec<String>,
}

/// The argument of an `include!`, `include_str!` or `include_bytes!`.
#[derive(Debug, PartialEq, Eq)]
enum Include {
    /// A literal path, relative to the including file's directory.
    Path(String),
    /// `concat!(env!("OUT_DIR"), "<literal>")`: a file the crate's own build script writes.
    OutDir,
    /// Any other form: the key cannot tell which file it reads.
    Other,
}

/// The include whose macro name is token `i`, or `None` when no include starts there. The macro may be named by path:
/// `std::`, `core::`, `::std::` and `::core::` read the same file as the plain name; any other path to a macro of
/// that name is [`Include::Other`] (the scan cannot tell what it reads, so the build fails rather than skip it).
/// A `use` that imports one of the macros (any path, with or without `as`) is [`Include::Other`] too: under another
/// name the calls are no include name the scan knows, so the import itself fails the build.
fn include_at(l: &Lexed, i: usize) -> Option<Include> {
    let named = l.toks.get(i).is_some_and(|t| t.kind == Kind::Ident)
        && matches!(l.s(i).trim_start_matches("r#"), "include_str" | "include_bytes" | "include");
    if named && in_use(l, i) {
        return Some(Include::Other);
    }
    let is_macro = named
        && l.s(i + 1) == "!"
        && l.s(i + 2) == "(";
    if !is_macro {
        return None;
    }
    // The path before the name: its segments, innermost first, and whether it starts with `::`.
    let (mut segs, mut leading, mut k) = (Vec::new(), false, i);
    while k >= 2 && l.is_path_sep(k - 2) {
        if k >= 3 && l.toks[k - 3].kind == Kind::Ident {
            segs.push(l.s(k - 3));
            k -= 3;
        } else {
            leading = true;
            break;
        }
    }
    let std_path = match segs.as_slice() {
        [] => !leading,
        [c] => matches!(*c, "std" | "core"),
        _ => false,
    };
    if !std_path {
        return Some(Include::Other);
    }
    let lit = |k: usize| l.toks.get(k).is_some_and(|t| t.kind == Kind::Lit) && l.s(k).starts_with('"');
    if lit(i + 3) && l.s(i + 4) == ")" {
        return Some(Include::Path(l.s(i + 3).trim_matches('"').to_string()));
    }
    let out_dir = ["concat", "!", "(", "env", "!", "(", "\"OUT_DIR\"", ")", ","];
    let closes = l.s(i + 13) == ")" && l.s(i + 14) == ")";
    if out_dir.iter().enumerate().all(|(j, s)| l.s(i + 3 + j) == *s) && lit(i + 12) && closes {
        return Some(Include::OutDir);
    }
    Some(Include::Other)
}

/// Whether token `i` is in the tree of a `use` item: walking back over what a use tree holds (names, `as`, `::`,
/// `{`, `}`, `,`, `*`) reaches `use`. Two adjacent names stop the walk unless one is `as` (`struct S { include: u8 }`).
fn in_use(l: &Lexed, i: usize) -> bool {
    let mut k = i;
    while k > 0 {
        k -= 1;
        match l.toks[k].kind {
            Kind::Ident if l.s(k) == "use" => return true,
            Kind::Ident if l.toks[k + 1].kind != Kind::Ident || l.s(k) == "as" || l.s(k + 1) == "as" => {}
            Kind::Punct(b':' | b'{' | b'}' | b',' | b'*') => {}
            _ => return false,
        }
    }
    false
}

/// The first names of the paths at `i`: `x` or the top-level entries of a `{ ... }` group.
fn heads(l: &Lexed, i: usize) -> Vec<String> {
    if l.s(i) != "{" {
        return vec![l.s(i).to_string()];
    }
    let end = rustlex::close_of(&l.toks, i).unwrap_or(l.toks.len());
    let mut out = Vec::new();
    let mut k = i + 1;
    while k < end {
        out.push(l.s(k).to_string());
        while k < end && l.s(k) != "," {
            k = if matches!(l.s(k), "{" | "(" | "[") { rustlex::close_of(&l.toks, k).unwrap_or(end) } else { k + 1 };
        }
        k += 1;
    }
    out
}

/// The names `l` reaches. `file_depth`: the module depth (`super::` chains this long or longer leave the family);
/// `root`: `main.rs`, where a bare `<m>::` and a bare crate-root item name are paths too.
fn names(
    l: &Lexed,
    file_depth: usize,
    root: Option<&BTreeMap<String, (usize, usize)>>,
    mods: &BTreeMap<String, Vec<String>>,
) -> Names {
    let mut n = Names::default();
    let put = |n: &mut Names, x: String| {
        if mods.contains_key(&x) {
            n.mods.insert(x);
        } else if !x.is_empty() {
            n.root.insert(x);
        }
    };
    for i in 0..l.toks.len() {
        if l.toks[i].kind != Kind::Ident {
            continue;
        }
        // Before the path-separator skip: an include may be named by path (`std::include_str!`).
        match include_at(l, i) {
            Some(Include::Path(p)) => {
                n.includes.insert(p);
                continue;
            }
            Some(Include::OutDir) => continue,
            Some(Include::Other) => {
                n.unfollowed.push(format!(":{}", l.line_of(i)));
                continue;
            }
            None => {}
        }
        if i >= 2 && l.is_path_sep(i - 2) {
            continue;
        }
        match l.s(i) {
            "crate" if l.is_path_sep(i + 1) && l.s(i.wrapping_sub(1)) != "$" => {
                heads(l, i + 3).into_iter().for_each(|x| put(&mut n, x))
            }
            "super" if l.is_path_sep(i + 1) => {
                let mut k = i;
                let mut c = 0;
                while l.s(k) == "super" && l.is_path_sep(k + 1) {
                    c += 1;
                    k += 3;
                }
                if c >= file_depth {
                    heads(l, k).into_iter().for_each(|x| put(&mut n, x));
                }
            }
            x => {
                if let Some(items) = root {
                    if mods.contains_key(x) && l.is_path_sep(i + 1) {
                        n.mods.insert(x.to_string());
                    } else if items.contains_key(x) {
                        n.root.insert(x.to_string());
                    }
                }
            }
        }
    }
    n
}

/// The top-level items of `main.rs` by name: the byte range of each.
fn root_items(l: &Lexed) -> BTreeMap<String, (usize, usize)> {
    let mut out = BTreeMap::new();
    let mut i = 0;
    while i < l.toks.len() {
        if ROOT_ITEMS.contains(&l.s(i)) && l.toks.get(i + 1).is_some_and(|t| t.kind == Kind::Ident) {
            let end = item_end(&l.text, &l.toks, i);
            let start = l.text[..l.toks[i].start].rfind('\n').map_or(0, |p| p + 1);
            out.insert(l.s(i + 1).to_string(), (start, l.toks.get(end - 1).map_or(l.text.len(), |t| t.end)));
            i = end;
        } else if matches!(l.s(i), "{" | "(" | "[") {
            i = rustlex::close_of(&l.toks, i).unwrap_or(l.toks.len());
        } else {
            i += 1;
        }
    }
    out
}

/// The `so` arm of the dispatch in `main.rs`.
fn so_arm(main: &str) -> Result<String, String> {
    let lines: Vec<&str> = main.lines().collect();
    let at = lines
        .iter()
        .position(|l| l.starts_with(SO_ARM))
        .ok_or_else(|| format!("src/main.rs: no `so` arm (a line starting `{SO_ARM}`)"))?;
    let end = (at + 1..lines.len())
        .find(|&k| {
            lines[k] == DISPATCH_CLOSE
                || (lines[k].starts_with(ARM_INDENT) && lines[k][ARM_INDENT.len()..].starts_with('"'))
        })
        .ok_or("src/main.rs: the `so` arm does not end")?;
    Ok(lines[at..end].join("\n") + "\n")
}

/// The type, trait and alias names a lexed file defines.
fn defined_types(l: &Lexed) -> BTreeSet<String> {
    (0..l.toks.len())
        .filter(|&i| matches!(l.s(i), "struct" | "enum" | "trait" | "type" | "union"))
        .map(|i| l.s(i + 1).to_string())
        .collect()
}

/// The identifiers of the headers of a lexed file's `impl` blocks.
fn impl_names(l: &Lexed) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for i in (0..l.toks.len()).filter(|&i| l.s(i) == "impl") {
        let mut k = i + 1;
        while k < l.toks.len() && !matches!(l.s(k), "{" | ";") {
            if l.toks[k].kind == Kind::Ident {
                out.insert(l.s(k).to_string());
            }
            k += 1;
        }
    }
    out
}

/// The identifiers a lexed file's `use crate::<m>...;` items bring in (every identifier of the item).
fn uses_of(l: &Lexed, m: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for i in (0..l.toks.len())
        .filter(|&i| l.s(i) == "use" && l.s(i + 1) == "crate" && l.is_path_sep(i + 2) && l.s(i + 4) == m)
    {
        let mut k = i + 5;
        while k < l.toks.len() && l.s(k) != ";" {
            if l.toks[k].kind == Kind::Ident {
                out.insert(l.s(k).to_string());
            }
            k += 1;
        }
    }
    out
}

/// Whether module `m` (its lexed files) implements something for a type of taken module `c` (`types`: the types
/// `c` defines): an `impl` header names one that `m` imports from `c`, or names `c` itself (`c::T`).
fn implements_for(files: &[(String, Lexed)], c: &str, types: &BTreeSet<String>) -> bool {
    let imps: BTreeSet<String> = files.iter().flat_map(|(_, l)| impl_names(l)).collect();
    let used: BTreeSet<String> = files.iter().flat_map(|(_, l)| uses_of(l, c)).collect();
    imps.iter().any(|t| types.contains(t) && (used.contains(t) || imps.contains(c)))
}

/// The modules outside `taken` that name a taken module and implement something for one of its types: they join.
fn impl_joins(
    taken: &BTreeSet<String>,
    lexed: &BTreeMap<String, Vec<(String, Lexed)>>,
    fam_names: &BTreeMap<String, Names>,
) -> Vec<(String, String)> {
    let taken_types: BTreeMap<&String, BTreeSet<String>> =
        taken.iter().map(|m| (m, lexed[m].iter().flat_map(|(_, l)| defined_types(l)).collect())).collect();
    fam_names
        .iter()
        .filter(|(m, _)| !taken.contains(*m))
        .filter(|(m, n)| n.mods.iter().any(|c| taken_types.get(c).is_some_and(|ts| implements_for(&lexed[*m], c, ts))))
        .map(|(m, _)| (m.clone(), "impl".to_string()))
        .collect()
}

/// Why the scan fails on an include it cannot follow.
const UNFOLLOWED: &str = "an include of no literal path (nor `concat!(env!(\"OUT_DIR\"), \"<file>\")`), or a `use` \
     of an include macro (call it by its own name instead): the product key cannot tell which file it reads";

/// Takes the literal includes of a `main.rs` part (`part`); an include it cannot follow is an error.
fn take_root_includes(out: &mut Closure, n: &Names, part: &str) -> Result<(), String> {
    if let Some(u) = n.unfollowed.first() {
        return Err(format!("src/main.rs ({part}){u}: {UNFOLLOWED}"));
    }
    out.files.extend(n.includes.iter().map(|p| normal(&format!("src/{p}"))));
    Ok(())
}

/// What `cargo xtask so` runs, from the sources under `xtask` (its `src/` and `build.rs`).
pub(crate) fn closure(xtask: &Path) -> Result<Closure, String> {
    let src = xtask.join("src");
    let fams = families(&src)?;
    let main_src = fs::read_to_string(src.join("main.rs")).map_err(|e| format!("src/main.rs: {e}"))?;
    let main = Lexed::of("src/main.rs", &main_src)?;
    let items = root_items(&main);
    // Each family's lexed files, once.
    let mut lexed: BTreeMap<String, Vec<(String, Lexed)>> = BTreeMap::new();
    for (m, files) in &fams {
        let mut v = Vec::new();
        for f in files.iter().filter(|f| f.ends_with(".rs")) {
            let t = fs::read_to_string(src.join(f)).map_err(|e| format!("src/{f}: {e}"))?;
            v.push((f.clone(), Lexed::of(&format!("src/{f}"), &t)?));
        }
        lexed.insert(m.clone(), v);
    }
    let mut fam_names: BTreeMap<String, Names> = BTreeMap::new();
    for (m, files) in &lexed {
        let mut all = Names::default();
        for (f, l) in files {
            let n = names(l, depth(f), None, &fams);
            all.mods.extend(n.mods);
            all.root.extend(n.root);
            let dir = f.rsplit_once('/').map_or("", |(d, _)| d);
            all.includes.extend(n.includes.into_iter().map(|p| normal(&format!("src/{dir}/{p}"))));
            all.unfollowed.extend(n.unfollowed.into_iter().map(|u| format!("src/{f}{u}")));
        }
        all.mods.remove(m);
        fam_names.insert(m.clone(), all);
    }
    let mut out = Closure {
        modules: BTreeSet::new(),
        files: BTreeSet::from(["build.rs".to_string()]),
        root_parts: BTreeMap::new(),
        why: BTreeMap::new(),
    };
    let mut mods_todo: Vec<(String, String)> = Vec::new();
    let mut root_todo: Vec<(String, String)> =
        ROOT_FNS.iter().map(|s| (s.to_string(), "main.rs:main".to_string())).collect();
    let arm = so_arm(&main_src)?;
    let arm_l = Lexed::of("src/main.rs (so arm)", &arm)?;
    let n = names(&arm_l, 1, Some(&items), &fams);
    take_root_includes(&mut out, &n, "so arm")?;
    mods_todo.extend(n.mods.into_iter().map(|m| (m, "main.rs:so-arm".to_string())));
    root_todo.extend(n.root.into_iter().map(|m| (m, "main.rs:so-arm".to_string())));
    out.root_parts.insert("main.rs:so-arm".into(), arm);
    loop {
        if let Some((r, from)) = root_todo.pop() {
            if r == "*" {
                return Err("a glob import of the crate root: name the items".into());
            }
            if out.root_parts.contains_key(&format!("main.rs:{r}")) {
                continue;
            }
            let (a, b) = *items
                .get(&r)
                .ok_or_else(|| format!("`crate::{r}`: no item of src/main.rs the scan can take by name"))?;
            let text = main_src[a..b].to_string();
            let l = Lexed::of(&format!("src/main.rs ({r})"), &text)?;
            let n = names(&l, 1, Some(&items), &fams);
            take_root_includes(&mut out, &n, &r)?;
            let me = format!("main.rs:{r}");
            mods_todo.extend(n.mods.into_iter().map(|m| (m, me.clone())));
            root_todo.extend(n.root.into_iter().map(|m| (m, me.clone())));
            out.why.insert(me.clone(), from);
            out.root_parts.insert(me, text);
            continue;
        }
        if let Some((m, from)) = mods_todo.pop() {
            if !out.modules.insert(m.clone()) {
                continue;
            }
            out.why.insert(m.clone(), from);
            let n = &fam_names[&m];
            if let Some(u) = n.unfollowed.first() {
                return Err(format!("{u}: {UNFOLLOWED}"));
            }
            mods_todo.extend(n.mods.iter().map(|x| (x.clone(), m.clone())));
            root_todo.extend(n.root.iter().map(|x| (x.clone(), m.clone())));
            out.files.extend(fams[&m].iter().map(|f| format!("src/{f}")));
            out.files.extend(n.includes.iter().cloned());
            continue;
        }
        let joins = impl_joins(&out.modules, &lexed, &fam_names);
        if joins.is_empty() {
            return Ok(out);
        }
        mods_todo.extend(joins);
    }
}

/// The dependency tables of a manifest the key reads; `[dev-dependencies]` are not linked into the binary.
const DEP_TABLES: &[&str] = &["dependencies", "build-dependencies"];

/// The crates this binary links (its path dependencies and theirs, every one a crate of the workspace) and the key's
/// inputs from them.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Deps {
    /// Each crate's directory, relative to `xtask` (`../crates/ld`).
    pub(crate) crates: BTreeSet<String>,
    /// The workspace's entries of the dependencies named `workspace = true`: `<name> <entry>`.
    pub(crate) entries: BTreeSet<String>,
    /// Each crate's `Cargo.toml`, every file below its `src/`, and the files those include from outside it.
    pub(crate) files: BTreeSet<String>,
}

/// The value of `key` in an inline table `{ a = 1, key = "v", c = [x, y] }`, quotes trimmed.
fn inline_field(table: &str, key: &str) -> Option<String> {
    let body = table.strip_prefix('{')?.strip_suffix('}')?;
    let mut depth = 0;
    let mut start = 0;
    let mut parts = Vec::new();
    for (i, c) in body.char_indices() {
        match c {
            '[' | '{' => depth += 1,
            ']' | '}' => depth -= 1,
            ',' if depth == 0 => {
                parts.push(&body[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    parts.push(&body[start..]);
    let (_, v) = parts.iter().filter_map(|p| p.split_once('=')).find(|(k, _)| k.trim() == key)?;
    Some(v.trim().trim_matches('"').to_string())
}

/// The lines `[table]`, `key`, `value` of a manifest, comments and blank lines left out.
fn manifest_lines(text: &str) -> Vec<(String, String, String)> {
    let mut table = String::new();
    let mut out = Vec::new();
    for line in text.lines() {
        let l = line.split(" #").next().unwrap_or("").trim();
        if l.is_empty() || l.starts_with('#') {
            continue;
        }
        if let Some(h) = l.strip_prefix('[') {
            table = h.trim_end_matches(']').trim().to_string();
            continue;
        }
        let (k, v) = l.split_once('=').unwrap_or((l, ""));
        out.push((table.clone(), k.trim().to_string(), v.trim().to_string()));
    }
    out
}

/// The crates `xtask/Cargo.toml` links, resolved through the workspace's manifest (`../Cargo.toml`), and their files.
/// A form the key cannot follow fails: a dependency that is not a path, a dependency table it does not read, a
/// library at another path than `src/lib.rs`, a build script of a dependency, an include of no literal path.
pub(crate) fn deps(xtask: &Path) -> Result<Deps, String> {
    let read = |rel: &str| fs::read_to_string(xtask.join(rel)).map_err(|e| format!("{rel}: {e}"));
    let workspace: BTreeMap<String, String> = manifest_lines(&read("../Cargo.toml")?)
        .into_iter()
        .filter(|(t, _, _)| t == "workspace.dependencies")
        .map(|(_, k, v)| (k, v))
        .collect();
    let mut out = Deps::default();
    let mut todo = vec![String::new()];
    while let Some(dir) = todo.pop() {
        let manifest = normal(&format!("{dir}/Cargo.toml"));
        for path in manifest_deps(&manifest, &read(&manifest)?, &workspace, &mut out.entries)? {
            if out.crates.insert(path.clone()) {
                todo.push(path);
            }
        }
    }
    for d in &out.crates {
        crate_files(xtask, d, &mut out.files)?;
    }
    Ok(out)
}

/// The path dependencies `manifest` (relative to `xtask`, its text `text`) names, as directories relative to
/// `xtask`; each `workspace = true` entry's resolution goes into `entries`.
fn manifest_deps(
    manifest: &str,
    text: &str,
    workspace: &BTreeMap<String, String>,
    entries: &mut BTreeSet<String>,
) -> Result<Vec<String>, String> {
    let dir = manifest.trim_end_matches("Cargo.toml");
    let dep_table = |t: &str| DEP_TABLES.iter().any(|d| t == *d || t.ends_with(&format!(".{d}")));
    let mut out = Vec::new();
    for (table, k, v) in manifest_lines(text) {
        let at = format!("{manifest}: [{table}] {k}");
        let sub_table = DEP_TABLES.iter().any(|d| table.starts_with(&format!("{d}.")));
        if (table.starts_with("target.") && dep_table(&table)) || sub_table {
            let only = "[dependencies] and [build-dependencies]";
            return Err(format!("{at}: the product key reads dependencies only from {only}"));
        }
        if (table == "lib" && k == "path") || (table == "package" && k == "build") {
            return Err(format!("{at}: the product key takes a crate's library from src/ and no build script"));
        }
        if !DEP_TABLES.contains(&table.as_str()) {
            continue;
        }
        let (name, from_workspace) = match k.strip_suffix(".workspace") {
            Some(n) => (n.to_string(), v == "true"),
            None => (k.clone(), inline_field(&v, "workspace").as_deref() == Some("true")),
        };
        let path = if from_workspace {
            let entry = workspace.get(&name).ok_or_else(|| format!("{at}: no [workspace.dependencies] entry {name}"))?;
            entries.insert(format!("{name} {entry}"));
            inline_field(entry, "path").map(|p| normal(&format!("../{p}")))
        } else {
            inline_field(&v, "path").map(|p| normal(&format!("{dir}{p}")))
        };
        out.push(path.ok_or_else(|| format!("{at}: not a path dependency: the product key cannot cover it"))?);
    }
    Ok(out)
}

/// Adds the files of the linked crate `d` (relative to `xtask`) to `files`: its `Cargo.toml`, every file below its
/// `src/`, and the files those include by literal path.
fn crate_files(xtask: &Path, d: &str, files: &mut BTreeSet<String>) -> Result<(), String> {
    if xtask.join(d).join("build.rs").exists() {
        return Err(format!("{d}/build.rs: the product key cannot follow what a dependency's build script reads"));
    }
    files.insert(format!("{d}/Cargo.toml"));
    let mut src = Vec::new();
    walk(&xtask.join(d).join("src"), "", &mut src)?;
    for f in src {
        let rel = format!("{d}/src/{f}");
        files.insert(rel.clone());
        if !f.ends_with(".rs") {
            continue;
        }
        let text = fs::read_to_string(xtask.join(&rel)).map_err(|e| format!("{rel}: {e}"))?;
        if !text.contains("include") {
            continue;
        }
        let l = Lexed::of(&rel, &text)?;
        let dir = rel.rsplit_once('/').map_or("", |(d, _)| d);
        for i in 0..l.toks.len() {
            match include_at(&l, i) {
                Some(Include::Path(p)) => {
                    files.insert(normal(&format!("{dir}/{p}")));
                }
                Some(_) => return Err(format!("{rel}:{}: {UNFOLLOWED}", l.line_of(i))),
                None => {}
            }
        }
    }
    Ok(())
}

/// The product key of xtask's product build ([`key_lines`]).
pub(crate) struct Key {
    pub(crate) closure: Closure,
    /// `xtask <file> <sha256>` per file (relative to `xtask`) and per part of `main.rs`, and `xtask workspace-dep
    /// <name> <entry>` per workspace dependency entry, sorted.
    pub(crate) lines: Vec<String>,
    /// What cargo must watch to rerun `build.rs` when a line would change (relative to `xtask`): `src`, each
    /// dependency's `src`, every other file of the key, and the manifests the dependencies are read from.
    pub(crate) watch: BTreeSet<String>,
}

/// The key of [`closure`] and [`deps`] under `xtask` (the text of each `main.rs` part written under `scratch` to be
/// summed), with `Cargo.toml`, which names the dependencies.
pub(crate) fn key_lines(xtask: &Path, scratch: &Path) -> Result<Key, String> {
    let c = closure(xtask)?;
    let d = deps(xtask)?;
    let mut files: BTreeSet<String> = c.files.iter().chain(&d.files).cloned().collect();
    files.insert("Cargo.toml".into());
    let mut watch: BTreeSet<String> = ["src".to_string(), "../Cargo.toml".to_string()].into();
    watch.extend(d.crates.iter().map(|c| format!("{c}/src")));
    let outside: Vec<String> =
        files.iter().filter(|f| !watch.iter().any(|w| f.starts_with(&format!("{w}/")))).cloned().collect();
    watch.extend(outside);
    let mut paths: Vec<(String, std::path::PathBuf)> = files.iter().map(|f| (f.clone(), xtask.join(f))).collect();
    fs::create_dir_all(scratch).map_err(|e| format!("{}: {e}", scratch.display()))?;
    for (name, text) in &c.root_parts {
        let p = scratch.join(format!("product-key.{}.txt", name.replace([':', '/'], "-")));
        fs::write(&p, text).map_err(|e| format!("{}: {e}", p.display()))?;
        paths.push((name.clone(), p));
    }
    let o = std::process::Command::new("sha256sum")
        .arg("--")
        .args(paths.iter().map(|(_, p)| p))
        .output()
        .map_err(|e| format!("sha256sum: {e}"))?;
    if !o.status.success() {
        return Err(format!("sha256sum: {}", String::from_utf8_lossy(&o.stderr).trim()));
    }
    let sums: Vec<String> = String::from_utf8_lossy(&o.stdout)
        .lines()
        .filter_map(|l| l.split_whitespace().next().map(String::from))
        .collect();
    if sums.len() != paths.len() {
        return Err(format!("sha256sum: {} sums for {} files", sums.len(), paths.len()));
    }
    let mut lines: Vec<String> = paths.iter().zip(sums).map(|((name, _), s)| format!("xtask {name} {s}")).collect();
    lines.extend(d.entries.iter().map(|e| format!("xtask workspace-dep {e}")));
    lines.sort();
    Ok(Key { closure: c, lines, watch })
}

#[cfg(test)]
mod tests;
