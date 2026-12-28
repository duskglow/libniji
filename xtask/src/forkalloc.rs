//! `fork-child-alloc` (static): no heap allocation in the body of a raw-fork test child.
//!
//! `selftest::in_child` / `in_child_quiet` / `spawn_child` fork without the host C library's after-fork
//! resets, and `in_library_child` forks through libniji's `fork`, which does not reset the host allocator
//! either: the child is a copy of the process with only the forking thread. When another test thread held
//! the allocator's lock at the fork, an allocation in the child deadlocks forever and hangs the
//! gate. A child body must work on memory made before the fork (statics, stack
//! arrays, buffers the parent built).
//!
//! The check, per test source: the raw-fork helpers are the selftest ones (unless the file defines its own
//! function of that name) and every local function that passes its argument on to one (`aborts`). For each
//! call of a helper, every closure argument and every argument naming a local function is a child body; the
//! body, and transitively each local function it calls, must contain none of [`ALLOCS`]. A deliberate
//! allocation carries `// fork-alloc-ok: <why>` on its line or the line above. A token-level tripwire, like
//! the other policy checks: library calls that allocate internally are not followed.

use crate::policy::{lex_cached, report, rust_files, strip, strip_marked_cached};
use crate::rustlex::{Kind, Tok, close_of as tok_close, lex};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::Path;
use std::sync::Arc;

/// The helpers of `niji_boundary::selftest` that run their `fn` argument in a forked child.
const HELPERS: &[&str] = &["in_child", "in_child_quiet", "spawn_child", "in_library_child"];

/// Tokens that allocate on the heap (the print macros write into libtest's capture buffer, a `Vec`).
const ALLOCS: &[&str] = &[
    "vec!", "format!", "String::", "Vec::", "VecDeque::", "Box::", "Rc::new", "Arc::new", "CString::", "OsString::", "PathBuf::", "HashMap::", "HashSet::", "BTreeMap::",
    "BTreeSet::", ".to_vec(", ".to_string(", ".to_owned(", ".into_owned(", ".to_path_buf(", ".collect", ".repeat(", ".concat(", ".join(", "print!", "println!",
    "eprint!", "eprintln!", "env::var(", "Command::new", "read_to_string(", "fs::read(", "read_dir(",
];

/// The waiver marker.
const WAIVER: &str = "fork-alloc-ok:";

/// One `fn` definition in a stripped source.
struct Def {
    name: String,
    /// Byte range of the body, braces included.
    body: (usize, usize),
    /// Byte range of the innermost enclosing function body (the whole file at top level).
    scope: (usize, usize),
}

fn ident(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// The byte offset of the bracket closing the one opened at `open`.
fn close_of(b: &[u8], open: usize) -> usize {
    let mut depth = 0i32;
    for (i, &c) in b.iter().enumerate().skip(open) {
        match c {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => {
                depth -= 1;
                if depth == 0 {
                    return i;
                }
            }
            _ => {}
        }
    }
    b.len()
}

fn defs(s: &str) -> Vec<Def> {
    let b = s.as_bytes();
    let mut out: Vec<Def> = Vec::new();
    let mut from = 0;
    while let Some(p) = s[from..].find("fn ") {
        let at = from + p;
        from = at + 3;
        if at > 0 && ident(b[at - 1]) {
            continue;
        }
        let name: String = s[at + 3..].bytes().take_while(|&c| ident(c)).map(char::from).collect();
        if name.is_empty() {
            continue;
        }
        let rest = &s[at..];
        let (Some(brace), semi) = (rest.find('{'), rest.find(';')) else { continue };
        if semi.is_some_and(|x| x < brace) {
            continue;
        }
        let open = at + brace;
        out.push(Def { name, body: (open, close_of(b, open)), scope: (0, b.len()) });
    }
    let spans: Vec<(usize, usize)> = out.iter().map(|d| d.body).collect();
    for d in &mut out {
        if let Some(sc) = spans.iter().filter(|sp| sp.0 < d.body.0 && d.body.1 <= sp.1).min_by_key(|sp| sp.1 - sp.0) {
            d.scope = *sc;
        }
    }
    out
}

/// The local definitions a bare call of `name` at `pos` can mean: those in the innermost scope holding `pos`.
fn resolve(defs: &[Def], name: &str, pos: usize) -> Vec<usize> {
    let seen: Vec<usize> = (0..defs.len()).filter(|&i| defs[i].name == name && defs[i].scope.0 <= pos && pos < defs[i].scope.1).collect();
    let Some(min) = seen.iter().map(|&i| defs[i].scope.1 - defs[i].scope.0).min() else { return Vec::new() };
    seen.into_iter().filter(|&i| defs[i].scope.1 - defs[i].scope.0 == min).collect()
}

/// `(name, offset of the name, offset of its '(')` for each plain call in `s[lo..hi]`: not a method, not a
/// macro, not a definition; a path call keeps only its last segment and is marked by `path`.
fn calls(s: &str, lo: usize, hi: usize) -> Vec<(String, usize, usize, bool)> {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = lo;
    while i < hi {
        if ident(b[i]) && (i == 0 || !ident(b[i - 1])) {
            let st = i;
            while i < hi && ident(b[i]) {
                i += 1;
            }
            if b.get(i) != Some(&b'(') || b[st].is_ascii_digit() {
                continue;
            }
            let before = s[..st].trim_end();
            if before.ends_with("fn") && !before.ends_with("_fn") || before.ends_with('.') {
                continue;
            }
            out.push((s[st..i].to_string(), st, i, before.ends_with("::")));
        } else {
            i += 1;
        }
    }
    out
}

/// Top-level arguments of the call whose '(' is at `open`, as byte ranges.
fn args(b: &[u8], open: usize) -> Vec<(usize, usize)> {
    let close = close_of(b, open);
    let mut out = Vec::new();
    let (mut depth, mut st) = (0i32, open + 1);
    for (i, &c) in b.iter().enumerate().take(close).skip(open + 1) {
        match c {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth -= 1,
            b',' if depth == 0 => {
                out.push((st, i));
                st = i + 1;
            }
            _ => {}
        }
    }
    out.push((st, close));
    out
}

fn line_of(s: &str, pos: usize) -> usize {
    s[..pos].bytes().filter(|&c| c == b'\n').count()
}

/// The first unwaived allocation in `s[lo..hi]` or in a local function it calls: (line, token, call chain).
fn alloc_in(s: &str, orig: &[&str], defs: &[Def], lo: usize, hi: usize, seen: &mut HashSet<usize>) -> Option<(usize, &'static str, String)> {
    let b = s.as_bytes();
    let waived = |line: usize| orig.get(line).is_some_and(|l| l.contains(WAIVER)) || line > 0 && orig.get(line - 1).is_some_and(|l| l.contains(WAIVER));
    for tok in ALLOCS {
        let mut from = lo;
        while let Some(p) = s[from..hi].find(tok) {
            let at = from + p;
            from = at + tok.len();
            if ident(tok.as_bytes()[0]) && at > 0 && ident(b[at - 1]) && !tok.ends_with("String::") {
                continue;
            }
            let line = line_of(s, at);
            if !waived(line) {
                return Some((line, tok, String::new()));
            }
        }
    }
    for (name, st, _, path) in calls(s, lo, hi) {
        if path {
            continue;
        }
        for d in resolve(defs, &name, st) {
            if (defs[d].body.0 <= st && st < defs[d].body.1) || !seen.insert(d) {
                continue;
            }
            if let Some((line, tok, via)) = alloc_in(s, orig, defs, defs[d].body.0, defs[d].body.1 + 1, seen) {
                return Some((line, tok, format!(" via {name}(){via}")));
            }
        }
    }
    None
}

/// Lint one test source; violations as `file:line: ...` lines; `None` when the file names no fork helper.
#[cfg(test)]
fn check_file(rel: &str, src: &str) -> Option<Vec<String>> {
    check_file_with(None, rel, src)
}

fn check_file_with(path: Option<&Path>, rel: &str, src: &str) -> Option<Vec<String>> {
    if !HELPERS.iter().any(|h| src.contains(h)) {
        return None;
    }
    let s = match path {
        Some(p) => strip_marked_cached(p, src).0.clone(),
        None => strip(src),
    };
    if !HELPERS.iter().any(|h| s.contains(h)) {
        return None;
    }
    let orig: Vec<&str> = src.lines().collect();
    let defs = defs(&s);
    let b = s.as_bytes();
    // The raw-fork names: the selftest helpers this file does not shadow, then every local function whose
    // body calls a raw-fork name (a wrapper such as `aborts`), to a fixpoint.
    let mut raw: HashSet<String> = HELPERS.iter().filter(|h| !defs.iter().any(|d| d.name == **h)).map(|h| (*h).to_string()).collect();
    let is_raw = |raw: &HashSet<String>, name: &str, st: usize| raw.contains(name) || HELPERS.contains(&name) && s[..st].ends_with("selftest::");
    // A wrapper passes on a parameter: an argument that is a bare name of no local function.
    let forwards = |st: usize, open: usize| {
        args(b, open).iter().any(|&(lo, hi)| {
            let a = s[lo..hi].trim();
            !a.is_empty() && a.bytes().all(ident) && resolve(&defs, a, st).is_empty()
        })
    };
    loop {
        let more: Vec<String> = defs
            .iter()
            .filter(|d| !raw.contains(&d.name) && calls(&s, d.body.0, d.body.1).iter().any(|(n, st, open, _)| is_raw(&raw, n, *st) && forwards(*st, *open)))
            .map(|d| d.name.clone())
            .collect();
        if more.is_empty() {
            break;
        }
        raw.extend(more);
    }
    let wrappers: Vec<(usize, usize)> = defs.iter().filter(|d| raw.contains(&d.name)).map(|d| d.body).collect();
    let mut errors = Vec::new();
    for (name, st, open, _) in calls(&s, 0, b.len()) {
        if !is_raw(&raw, &name, st) || wrappers.iter().any(|w| w.0 <= st && st < w.1) {
            continue;
        }
        for (lo, hi) in args(b, open) {
            let a = s[lo..hi].trim();
            let a0 = lo + (s[lo..hi].len() - s[lo..hi].trim_start().len());
            let body = if a.starts_with('|') || a.starts_with("move |") {
                Some(vec![(a0, hi)])
            } else if !a.is_empty() && a.bytes().all(|c| ident(c) || c == b':') {
                let last = a.rsplit("::").next().unwrap_or(a);
                Some(resolve(&defs, last, st).into_iter().map(|d| (defs[d].body.0, defs[d].body.1 + 1)).collect())
            } else {
                None
            };
            for (blo, bhi) in body.unwrap_or_default() {
                if let Some((line, tok, via)) = alloc_in(&s, &orig, &defs, blo, bhi, &mut HashSet::new()) {
                    errors.push(format!("{rel}:{}: `{tok}` allocates in a raw-fork child body ({name} at line {}{via}) - build it before the fork, or `// {WAIVER} <why>`", line + 1, line_of(&s, st) + 1));
                }
            }
        }
    }
    Some(errors)
}

pub fn fork_child_alloc(root: &Path) -> Result<(), String> {
    let mut files = Vec::new();
    let crates_dir = root.join("crates");
    for (p, _) in crate::repo_cache::read_dir_entries(&crates_dir)
        .ok_or_else(|| format!("cannot read {}", crates_dir.display()))?
        .iter()
    {
        rust_files(&p.join("tests"), &mut files);
    }
    files.sort();
    let mut errors = Vec::new();
    let mut scanned = 0;
    for f in &files {
        let Ok(src) = crate::repo_cache::read_to_string(f) else { continue };
        let rel = f.strip_prefix(root).unwrap_or(f).display().to_string();
        if let Some(e) = check_file_with(Some(f), &rel, &src) {
            scanned += 1;
            errors.extend(e);
        }
    }
    report("fork-child-alloc", scanned, errors)
}

/// The fork child's reset of the library's process-wide locks (D-22.38).
const FORK_RS: &str = "crates/boundary/src/fork.rs";
const REGISTRY: &str = "fn free_gone_holders";
const LOCK_PRIMITIVES: &[&str] = &["RawMutex", "SpinLock", "GroupMutex"];
const FORK_CHILD_ROOT: &str = "niji_boundary::fork::child_reset";
const FORK_LOCK_ROOT: &str = "niji_boundary::fork::lock_all";
const FORK_REGISTRY_FN: &str = "niji_boundary::fork::free_gone_holders";

struct ParsedFile {
    lexed: Arc<(String, Vec<Tok>)>,
}

struct FileView<'a> {
    rel: &'a str,
    file: usize,
    blank: &'a str,
    toks: &'a [Tok],
}

impl<'a> FileView<'a> {
    fn text(&self, t: &Tok) -> &'a str {
        &self.blank[t.start..t.end]
    }

    fn punct(&self, i: usize, c: u8) -> bool {
        self.toks.get(i).is_some_and(|t| t.kind == Kind::Punct(c))
    }

    fn ident(&self, i: usize, w: &str) -> bool {
        self.toks.get(i).is_some_and(|t| t.kind == Kind::Ident && self.text(t) == w)
    }

    fn ident_str(&self, i: usize) -> Option<&'a str> {
        self.toks.get(i).filter(|t| t.kind == Kind::Ident).map(|t| self.text(t))
    }
}

struct Scope {
    mpath: String,
    kroot: String,
    imports: HashMap<String, String>,
    globs: Vec<String>,
    local_mods: HashSet<String>,
}

struct TypeDef {
    scope: usize,
    fields: Vec<Vec<String>>,
}

struct StaticDecl {
    rel: String,
    line: usize,
    name: String,
    canon: String,
    scope: usize,
    type_paths: Vec<Vec<String>>,
}

struct FuncDef {
    scope: usize,
    file: usize,
    body: std::ops::Range<usize>,
}

#[derive(Default)]
struct Reach {
    funcs: HashSet<String>,
    callees: HashMap<String, Vec<String>>,
    chained_handle: HashSet<String>,
}

#[derive(Default)]
struct Workspace {
    files: Vec<ParsedFile>,
    scopes: Vec<Scope>,
    types: HashMap<String, TypeDef>,
    statics: Vec<StaticDecl>,
    funcs: HashMap<String, FuncDef>,
    reexports: HashMap<String, String>,
    lex_errors: Vec<String>,
}

/// Canonical `(crate_root, module_path)` for `crates/<crate>/src/<module>.rs`.
fn module_path(rel: &str) -> Option<(String, String)> {
    let norm = rel.replace('\\', "/");
    let rest = norm.strip_prefix("crates/")?;
    let (krate, file) = rest.split_once("/src/")?;
    let mod_part = file.strip_suffix(".rs")?.trim_end_matches("/mod");
    let kroot = match krate {
        "core" => "niji".to_string(),
        "spectest" => "spectest".to_string(),
        other => format!("niji_{}", other.replace('-', "_")),
    };
    let mpath = if matches!(mod_part, "lib" | "main" | "mod") {
        kroot.clone()
    } else {
        format!("{kroot}::{}", mod_part.replace('/', "::"))
    };
    Some((kroot, mpath))
}

fn find_top(toks: &[Tok], lo: usize, hi: usize, target: u8) -> Option<usize> {
    let mut i = lo;
    while i < hi {
        match toks[i].kind {
            Kind::Punct(c) if c == target => return Some(i),
            Kind::Punct(b'(' | b'[' | b'{') => i = tok_close(toks, i).unwrap_or(hi).min(hi).max(i + 1),
            _ => i += 1,
        }
    }
    None
}

fn close_angle(toks: &[Tok], start: usize, hi: usize) -> usize {
    let mut depth = 0usize;
    let mut i = start;
    while i < hi {
        match toks[i].kind {
            Kind::Punct(b'(' | b'[' | b'{') => i = tok_close(toks, i).unwrap_or(hi).min(hi).max(i + 1),
            Kind::Punct(b'<') => {
                depth += 1;
                i += 1;
            }
            Kind::Punct(b'>') => {
                let arrow = i > start
                    && matches!(toks[i - 1].kind, Kind::Punct(b'-' | b'='))
                    && toks[i - 1].end == toks[i].start;
                i += 1;
                if !arrow {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        return i;
                    }
                }
            }
            _ => i += 1,
        }
    }
    hi
}

fn read_path(view: &FileView<'_>, start: usize, hi: usize) -> (Vec<String>, usize) {
    let mut i = start;
    if i + 1 < hi && view.punct(i, b':') && view.punct(i + 1, b':') {
        i += 2;
    }
    let mut segs = Vec::new();
    while i < hi
        && let Some(w) = view.ident_str(i)
    {
        segs.push(w.to_string());
        i += 1;
        if i + 2 < hi && view.punct(i, b':') && view.punct(i + 1, b':') && view.ident_str(i + 2).is_some() {
            i += 2;
        } else {
            break;
        }
    }
    (segs, i)
}

fn is_cfg_test(blank: &str, toks: &[Tok]) -> bool {
    let v = FileView { rel: "", file: 0, blank, toks };
    if toks.len() < 4 || !v.ident(0, "cfg") || !v.punct(1, b'(') || !v.punct(toks.len() - 1, b')') {
        return false;
    }
    let inner_len = toks.len() - 3;
    if inner_len == 1 && v.ident(2, "test") {
        return true;
    }
    if inner_len < 4 || !v.ident(2, "all") || !v.punct(3, b'(') || !v.punct(toks.len() - 2, b')') {
        return false;
    }
    let mut i = 4;
    let hi = toks.len() - 2;
    while i < hi {
        let next = find_top(toks, i, hi, b',').unwrap_or(hi);
        if next == i + 1 && v.ident(i, "test") {
            return true;
        }
        i = (next + 1).min(hi);
    }
    false
}

fn skip_attr(view: &FileView<'_>, k: usize, hi: usize) -> Option<(usize, bool)> {
    if !view.punct(k, b'#') {
        return None;
    }
    let inner = k + 1 < hi && view.punct(k + 1, b'!');
    let open = if inner { k + 2 } else { k + 1 };
    if open >= hi || !view.punct(open, b'[') {
        return None;
    }
    let end = tok_close(view.toks, open).unwrap_or(hi).min(hi);
    let test = !inner && end > open + 1 && is_cfg_test(view.blank, &view.toks[open + 1..end - 1]);
    Some((end, test))
}

fn skip_modifiers(view: &FileView<'_>, mut k: usize, hi: usize) -> (usize, bool) {
    let mut is_pub = false;
    while k < hi {
        match view.ident_str(k) {
            Some("pub") => {
                is_pub = true;
                k += 1;
                if k < hi && view.punct(k, b'(') {
                    k = tok_close(view.toks, k).unwrap_or(hi).min(hi);
                }
            }
            Some("unsafe" | "const" | "async") => k += 1,
            Some("extern") => {
                k += 1;
                if k < hi && view.toks[k].kind == Kind::Lit {
                    k += 1;
                }
            }
            _ => break,
        }
    }
    (k, is_pub)
}

fn skip_macro_rules(view: &FileView<'_>, k: usize, hi: usize) -> usize {
    let mut j = k + 2;
    while j < hi && !matches!(view.toks[j].kind, Kind::Punct(b'(' | b'[' | b'{')) {
        j += 1;
    }
    if j >= hi {
        return hi;
    }
    let end = tok_close(view.toks, j).unwrap_or(hi).min(hi);
    end + usize::from(end < hi && view.punct(end, b';'))
}

fn read_use_segs(view: &FileView<'_>, mut i: usize, hi: usize, prefix: &[String]) -> (Vec<String>, usize) {
    if i + 1 < hi && view.punct(i, b':') && view.punct(i + 1, b':') {
        i += 2;
    }
    let mut segs = prefix.to_vec();
    while i < hi {
        if let Some(w) = view.ident_str(i) {
            segs.push(w.to_string());
            i += 1;
        } else if view.punct(i, b'*') {
            segs.push("*".to_string());
            i += 1;
            break;
        } else {
            break;
        }
        if i + 1 < hi && view.punct(i, b':') && view.punct(i + 1, b':') {
            i += 2;
        } else {
            break;
        }
    }
    (segs, i)
}

fn record_use_leaf(mut segs: Vec<String>, alias: Option<String>, out: &mut Vec<(String, Vec<String>)>) {
    if segs.last().is_some_and(|s| s == "self") {
        segs.pop();
    }
    if segs.is_empty() {
        return;
    }
    if segs.last().is_some_and(|s| s == "*") {
        segs.pop();
        if !segs.is_empty() {
            out.push(("*".to_string(), segs));
        }
        return;
    }
    let name = alias.or_else(|| segs.last().cloned()).unwrap_or_default();
    if !name.is_empty() && name != "_" {
        out.push((name, segs));
    }
}

fn parse_use_tree(
    view: &FileView<'_>,
    lo: usize,
    hi: usize,
    prefix: &[String],
    out: &mut Vec<(String, Vec<String>)>,
) {
    let mut i = lo;
    while i < hi {
        if view.punct(i, b'{') {
            let end = tok_close(view.toks, i).unwrap_or(hi).min(hi);
            parse_use_tree(view, i + 1, end.saturating_sub(1), prefix, out);
            i = end + usize::from(end < hi && view.punct(end, b','));
            continue;
        }
        let (segs, next) = read_use_segs(view, i, hi, prefix);
        if segs.len() == prefix.len() {
            i += 1;
            continue;
        }
        i = next;
        if i < hi && view.punct(i, b'{') {
            let end = tok_close(view.toks, i).unwrap_or(hi).min(hi);
            parse_use_tree(view, i + 1, end.saturating_sub(1), &segs, out);
            i = end;
        } else {
            let alias = if i + 1 < hi && view.ident(i, "as") {
                let a = view.ident_str(i + 1).map(str::to_string);
                i += 2;
                a
            } else {
                None
            };
            record_use_leaf(segs, alias, out);
        }
        if i < hi && view.punct(i, b',') {
            i += 1;
        }
    }
}

fn follow_reexports(mut p: String, reexports: &HashMap<String, String>) -> String {
    for _ in 0..8 {
        let Some(next) = reexports.get(&p) else { break };
        p = next.clone();
    }
    p
}

fn resolve_segs(segs: &[String], scope: &Scope, reexports: &HashMap<String, String>) -> String {
    let Some((first, rest)) = segs.split_first() else {
        return String::new();
    };
    let join = |base: &str, tail: &[String]| -> String {
        if tail.is_empty() { base.to_string() } else { format!("{base}::{}", tail.join("::")) }
    };
    let raw = match first.as_str() {
        "crate" => join(&scope.kroot, rest),
        "self" => join(&scope.mpath, rest),
        "super" => {
            let mut base: Vec<&str> = scope.mpath.split("::").collect();
            let mut idx = 0;
            while idx < segs.len() && segs[idx] == "super" {
                if base.len() > 1 {
                    base.pop();
                }
                idx += 1;
            }
            join(&base.join("::"), &segs[idx..])
        }
        other => {
            if let Some(imported) = scope.imports.get(other) {
                join(imported, rest)
            } else if scope.local_mods.contains(other) {
                format!("{}::{}", scope.mpath, segs.join("::"))
            } else if rest.is_empty() {
                format!("{}::{other}", scope.mpath)
            } else {
                segs.join("::")
            }
        }
    };
    follow_reexports(raw, reexports)
}

fn resolve_candidates(segs: &[String], scope: &Scope, reexports: &HashMap<String, String>) -> Vec<String> {
    let mut out = vec![resolve_segs(segs, scope, reexports)];
    let Some(first) = segs.first().map(String::as_str) else {
        return out;
    };
    let direct = matches!(first, "crate" | "self" | "super")
        || scope.imports.contains_key(first)
        || scope.local_mods.contains(first);
    if !direct && !scope.globs.is_empty() {
        let tail = segs.join("::");
        for g in &scope.globs {
            out.push(follow_reexports(format!("{g}::{tail}"), reexports));
        }
    }
    out
}

fn skip_type_atom(view: &FileView<'_>, mut i: usize, hi: usize) -> usize {
    while i < hi {
        let skip = view.toks[i].kind == Kind::Life
            || matches!(view.ident_str(i), Some("mut" | "const" | "dyn" | "impl"))
            || matches!(view.toks[i].kind, Kind::Punct(b'&' | b'*'));
        if !skip {
            break;
        }
        i += 1;
    }
    if i >= hi {
        return hi;
    }
    if matches!(view.toks[i].kind, Kind::Punct(b'(' | b'[')) {
        return tok_close(view.toks, i).unwrap_or(hi).min(hi);
    }
    if view.toks[i].kind == Kind::Ident {
        let (_, mut next) = read_path(view, i, hi);
        if next < hi && view.punct(next, b'<') {
            next = close_angle(view.toks, next, hi);
        }
        return next;
    }
    i + 1
}

/// Owned type paths inside `view.toks[lo..hi]` (skips references, raw pointers, fn pointers,
/// const generic blocks, array lengths, and `PhantomData`).
fn extract_type_paths(view: &FileView<'_>, lo: usize, hi: usize, out: &mut Vec<Vec<String>>) {
    let mut i = lo;
    while i < hi {
        match view.toks[i].kind {
            Kind::Punct(b'&' | b'*') => i = skip_type_atom(view, i + 1, hi),
            Kind::Punct(b'{') => i = tok_close(view.toks, i).unwrap_or(hi).min(hi).max(i + 1),
            Kind::Punct(b'[') => {
                let end = tok_close(view.toks, i).unwrap_or(hi).min(hi).max(i + 1);
                let inner_hi = end.saturating_sub(1);
                let sub_hi = find_top(view.toks, i + 1, inner_hi, b';').unwrap_or(inner_hi);
                extract_type_paths(view, i + 1, sub_hi, out);
                i = end;
            }
            Kind::Ident => i = extract_type_ident(view, i, hi, out),
            _ => i += 1,
        }
    }
}

fn extract_type_ident(view: &FileView<'_>, i: usize, hi: usize, out: &mut Vec<Vec<String>>) -> usize {
    let w = view.text(&view.toks[i]);
    if w == "fn" && i + 1 < hi && view.punct(i + 1, b'(') {
        let mut next = tok_close(view.toks, i + 1).unwrap_or(hi).min(hi);
        if next + 1 < hi && view.punct(next, b'-') && view.punct(next + 1, b'>') {
            next = skip_type_atom(view, next + 2, hi);
        }
        return next;
    }
    if w == "unsafe" || w == "extern" {
        let mut j = i + 1;
        if w == "extern" && j < hi && view.toks[j].kind == Kind::Lit {
            j += 1;
        }
        return if j < hi && view.ident(j, "fn") { j } else { i + 1 };
    }
    let (segs, next) = read_path(view, i, hi);
    if segs.last().is_some_and(|s| s == "PhantomData") {
        return if next < hi && view.punct(next, b'<') {
            close_angle(view.toks, next, hi)
        } else {
            next
        };
    }
    if !segs.is_empty() {
        out.push(segs);
    }
    next.max(i + 1)
}

fn extract_fields(view: &FileView<'_>, open: usize, close: usize, is_tuple: bool) -> Vec<Vec<String>> {
    let mut out = Vec::new();
    let mut i = open + 1;
    let hi = close.saturating_sub(1);
    while i < hi {
        let comma = find_top(view.toks, i, hi, b',');
        let f_hi = comma.unwrap_or(hi);
        let mut f_lo = i;
        while let Some((end, _)) = skip_attr(view, f_lo, f_hi) {
            f_lo = end;
        }
        if is_tuple {
            let (ty_lo, _) = skip_modifiers(view, f_lo, f_hi);
            extract_type_paths(view, ty_lo, f_hi, &mut out);
        } else if let Some(colon) = find_top(view.toks, f_lo, f_hi, b':') {
            extract_type_paths(view, colon + 1, f_hi, &mut out);
        }
        i = comma.map_or(hi, |c| c + 1);
    }
    out
}

fn is_handle_method(m: &str) -> bool {
    m.starts_with("reset") || m.starts_with("lock") || m.starts_with("after_fork")
}

/// `Some(true)`: a handle method is called on the expression (or a field projection of it).
/// `Some(false)`: a non-handle method (such as `is_locked`) is called.
/// `None`: no method call follows (bare value, `&S`, or `&S.field`).
fn chained_handle_method(view: &FileView<'_>, mut j: usize, hi: usize) -> Option<bool> {
    while j + 1 < hi && view.punct(j, b'.') {
        if let Some(m) = view.ident_str(j + 1) {
            let mut a = j + 2;
            if a + 2 < hi && view.punct(a, b':') && view.punct(a + 1, b':') && view.punct(a + 2, b'<') {
                a = close_angle(view.toks, a + 2, hi);
            }
            if a < hi && view.punct(a, b'(') {
                return Some(is_handle_method(m));
            }
            j += 2;
        } else if view.toks[j + 1].kind == Kind::Lit {
            j += 2;
        } else {
            break;
        }
    }
    None
}

fn body_has_handle_method(view: &FileView<'_>, body: std::ops::Range<usize>) -> bool {
    let hi = body.end;
    let mut k = body.start;
    while k + 1 < hi {
        if view.punct(k, b'.') && view.ident_str(k + 1).is_some_and(is_handle_method) {
            return true;
        }
        k += 1;
    }
    false
}

fn next_item_head(view: &FileView<'_>, mut k: usize, hi: usize, cfg_test: &mut bool) -> (usize, bool) {
    while let Some((end, test)) = skip_attr(view, k, hi) {
        *cfg_test |= test;
        k = end;
    }
    skip_modifiers(view, k, hi)
}

fn for_each_path(view: &FileView<'_>, body: std::ops::Range<usize>, mut f: impl FnMut(&[String], usize)) {
    let (lo, hi) = (body.start, body.end);
    let mut k = lo;
    while k < hi {
        if view.toks[k].kind != Kind::Ident {
            k += 1;
            continue;
        }
        let prev_dot = k > lo && view.punct(k - 1, b'.');
        let (segs, j) = read_path(view, k, hi);
        if !prev_dot && !segs.is_empty() {
            f(&segs, j);
        }
        k = j.max(k + 1);
    }
}

impl Workspace {
    fn scan_file(&mut self, path: Option<&Path>, rel: &str, src: &str) {
        let Some((kroot, mpath)) = module_path(rel) else { return };
        let lexed = match path {
            Some(p) => lex_cached(p, src),
            None => lex(src).map(Arc::new),
        };
        let Some(lexed) = lexed else {
            self.lex_errors.push(format!("{rel}: cannot lex source"));
            return;
        };
        let file = self.files.len();
        let view = FileView { rel, file, blank: &lexed.0, toks: &lexed.1 };
        self.scan_scope(&view, 0, lexed.1.len(), &mpath, &kroot);
        self.files.push(ParsedFile { lexed });
    }

    fn scan_scope(&mut self, view: &FileView<'_>, lo: usize, hi: usize, mpath: &str, kroot: &str) {
        let scope = self.scan_scope_header(view, lo, hi, mpath, kroot);
        self.scan_scope_items(view, lo, hi, scope);
    }

    fn scan_scope_header(&mut self, view: &FileView<'_>, lo: usize, hi: usize, mpath: &str, kroot: &str) -> usize {
        let mut local_mods = HashSet::new();
        let mut raw_uses: Vec<(String, Vec<String>, bool)> = Vec::new();
        let (mut k, mut cfg_test) = (lo, false);
        while k < hi {
            let (next, is_pub) = next_item_head(view, k, hi, &mut cfg_test);
            k = next;
            if k >= hi {
                break;
            }
            if view.ident(k, "mod")
                && let Some(mname) = view.ident_str(k + 1)
                && k + 2 < hi
                && (view.punct(k + 2, b';') || view.punct(k + 2, b'{'))
            {
                if !cfg_test {
                    local_mods.insert(mname.to_string());
                }
                cfg_test = false;
                k = if view.punct(k + 2, b';') {
                    k + 3
                } else {
                    tok_close(view.toks, k + 2).unwrap_or(hi).min(hi)
                };
                continue;
            }
            if view.ident(k, "use") {
                let semi = find_top(view.toks, k + 1, hi, b';').unwrap_or(hi);
                if !cfg_test {
                    let mut entries = Vec::new();
                    parse_use_tree(view, k + 1, semi, &[], &mut entries);
                    for (name, full) in entries {
                        raw_uses.push((name, full, is_pub));
                    }
                }
                cfg_test = false;
                k = (semi + 1).min(hi);
                continue;
            }
            k = advance_past_token(view, k, hi, &mut cfg_test);
        }
        self.finish_scope(mpath, kroot, local_mods, raw_uses)
    }

    fn finish_scope(
        &mut self,
        mpath: &str,
        kroot: &str,
        local_mods: HashSet<String>,
        raw_uses: Vec<(String, Vec<String>, bool)>,
    ) -> usize {
        let mut scope = Scope {
            mpath: mpath.to_string(),
            kroot: kroot.to_string(),
            imports: HashMap::new(),
            globs: Vec::new(),
            local_mods,
        };
        let empty = HashMap::new();
        for (name, full, is_pub) in raw_uses {
            let resolved = resolve_segs(&full, &scope, &empty);
            if name == "*" {
                scope.globs.push(resolved);
            } else {
                if is_pub {
                    self.reexports.insert(format!("{mpath}::{name}"), resolved.clone());
                }
                scope.imports.insert(name, resolved);
            }
        }
        let idx = self.scopes.len();
        self.scopes.push(scope);
        idx
    }

    fn scan_scope_items(&mut self, view: &FileView<'_>, lo: usize, hi: usize, scope: usize) {
        let (mut k, mut cfg_test) = (lo, false);
        while k < hi {
            let (next, _) = next_item_head(view, k, hi, &mut cfg_test);
            k = next;
            if k >= hi {
                break;
            }
            if let Some(after) = self.try_scan_item(view, k, hi, scope, cfg_test) {
                cfg_test = false;
                k = after;
                continue;
            }
            if matches!(view.toks[k].kind, Kind::Punct(b'(' | b'[' | b'{')) {
                let end = tok_close(view.toks, k).unwrap_or(hi).min(hi).max(k + 1);
                if !cfg_test && (view.punct(k, b'{') || (k > lo && view.punct(k - 1, b'!'))) {
                    self.scan_nested_statics(view, k + 1, end.saturating_sub(1), scope);
                }
                cfg_test = false;
                k = end;
                continue;
            }
            if view.punct(k, b';') {
                cfg_test = false;
            }
            k += 1;
        }
    }

    fn try_scan_item(
        &mut self,
        view: &FileView<'_>,
        k: usize,
        hi: usize,
        scope: usize,
        cfg_test: bool,
    ) -> Option<usize> {
        let word = view.ident_str(k)?;
        match word {
            "macro_rules" if k + 1 < hi && view.punct(k + 1, b'!') => Some(skip_macro_rules(view, k, hi)),
            "mod" => self.scan_mod(view, k, hi, scope, cfg_test),
            "struct" => self.scan_struct(view, k, hi, scope, cfg_test),
            "enum" => self.scan_enum(view, k, hi, scope, cfg_test),
            "type" => self.scan_type_alias(view, k, hi, scope, cfg_test),
            "static" => self.scan_static(view, k, hi, scope, cfg_test),
            "fn" => self.scan_fn(view, k, hi, scope, cfg_test),
            _ => None,
        }
    }

    fn scan_mod(&mut self, view: &FileView<'_>, k: usize, hi: usize, scope: usize, cfg_test: bool) -> Option<usize> {
        let mname = view.ident_str(k + 1)?;
        if k + 2 < hi && view.punct(k + 2, b';') {
            return Some(k + 3);
        }
        if k + 2 < hi && view.punct(k + 2, b'{') {
            let end = tok_close(view.toks, k + 2).unwrap_or(hi).min(hi);
            if !cfg_test {
                let sub = format!("{}::{mname}", self.scopes[scope].mpath);
                let kroot = self.scopes[scope].kroot.clone();
                self.scan_scope(view, k + 3, end.saturating_sub(1), &sub, &kroot);
            }
            return Some(end);
        }
        None
    }

    fn scan_struct(&mut self, view: &FileView<'_>, k: usize, hi: usize, scope: usize, cfg_test: bool) -> Option<usize> {
        let sname = view.ident_str(k + 1)?;
        let mut j = k + 2;
        if j < hi && view.punct(j, b'<') {
            j = close_angle(view.toks, j, hi);
        }
        if j < hi && view.punct(j, b'(') {
            let end = tok_close(view.toks, j).unwrap_or(hi).min(hi);
            if !cfg_test {
                let fields = extract_fields(view, j, end, true);
                let canon = format!("{}::{sname}", self.scopes[scope].mpath);
                self.types.insert(canon, TypeDef { scope, fields });
            }
            return Some(find_top(view.toks, end, hi, b';').map_or(end, |s| s + 1));
        }
        while j < hi && !matches!(view.toks[j].kind, Kind::Punct(b'{' | b';')) {
            j = match view.toks[j].kind {
                Kind::Punct(b'(' | b'[') => tok_close(view.toks, j).unwrap_or(hi).min(hi).max(j + 1),
                Kind::Punct(b'<') => close_angle(view.toks, j, hi),
                _ => j + 1,
            };
        }
        if j < hi && view.punct(j, b'{') {
            let end = tok_close(view.toks, j).unwrap_or(hi).min(hi);
            if !cfg_test {
                let fields = extract_fields(view, j, end, false);
                let canon = format!("{}::{sname}", self.scopes[scope].mpath);
                self.types.insert(canon, TypeDef { scope, fields });
            }
            return Some(end);
        }
        Some((j + 1).min(hi))
    }

    fn scan_enum(&mut self, view: &FileView<'_>, k: usize, hi: usize, scope: usize, cfg_test: bool) -> Option<usize> {
        let ename = view.ident_str(k + 1)?;
        let mut j = k + 2;
        while j < hi && !view.punct(j, b'{') {
            j = match view.toks[j].kind {
                Kind::Punct(b'(' | b'[') => tok_close(view.toks, j).unwrap_or(hi).min(hi).max(j + 1),
                Kind::Punct(b'<') => close_angle(view.toks, j, hi),
                _ => j + 1,
            };
        }
        if j >= hi {
            return Some(hi);
        }
        let end = tok_close(view.toks, j).unwrap_or(hi).min(hi);
        if !cfg_test {
            let mut fields = Vec::new();
            let mut vi = j + 1;
            let vhi = end.saturating_sub(1);
            while vi < vhi {
                if matches!(view.toks[vi].kind, Kind::Punct(b'(' | b'{')) {
                    let vcl = tok_close(view.toks, vi).unwrap_or(vhi).min(vhi).max(vi + 1);
                    fields.extend(extract_fields(view, vi, vcl, view.punct(vi, b'(')));
                    vi = vcl;
                } else {
                    vi += 1;
                }
            }
            let canon = format!("{}::{ename}", self.scopes[scope].mpath);
            self.types.insert(canon, TypeDef { scope, fields });
        }
        Some(end)
    }

    fn scan_type_alias(
        &mut self,
        view: &FileView<'_>,
        k: usize,
        hi: usize,
        scope: usize,
        cfg_test: bool,
    ) -> Option<usize> {
        let tname = view.ident_str(k + 1)?;
        let semi = find_top(view.toks, k + 2, hi, b';');
        let bound = semi.unwrap_or(hi);
        if !cfg_test
            && let Some(eq) = find_top(view.toks, k + 2, bound, b'=')
        {
            let mut fields = Vec::new();
            extract_type_paths(view, eq + 1, bound, &mut fields);
            let canon = format!("{}::{tname}", self.scopes[scope].mpath);
            self.types.insert(canon, TypeDef { scope, fields });
        }
        Some(semi.map_or(hi, |s| s + 1))
    }

    fn scan_static(&mut self, view: &FileView<'_>, k: usize, hi: usize, scope: usize, cfg_test: bool) -> Option<usize> {
        let mut j = k + 1;
        if j < hi && view.ident(j, "mut") {
            j += 1;
        }
        let sname = view.ident_str(j).filter(|_| j + 1 < hi && view.punct(j + 1, b':'))?;
        let ty_lo = j + 2;
        let semi = find_top(view.toks, ty_lo, hi, b';');
        let bound = semi.unwrap_or(hi);
        if !cfg_test
            && let Some(eq) = find_top(view.toks, ty_lo, bound, b'=')
        {
            let mut type_paths = Vec::new();
            extract_type_paths(view, ty_lo, eq, &mut type_paths);
            let canon = format!("{}::{sname}", self.scopes[scope].mpath);
            self.statics.push(StaticDecl {
                rel: view.rel.to_string(),
                line: line_of(view.blank, view.toks[k].start) + 1,
                name: sname.to_string(),
                canon,
                scope,
                type_paths,
            });
        }
        Some(semi.map_or(hi, |s| s + 1))
    }

    fn scan_fn(&mut self, view: &FileView<'_>, k: usize, hi: usize, scope: usize, cfg_test: bool) -> Option<usize> {
        let fname = view.ident_str(k + 1)?;
        let mut j = k + 2;
        while j < hi && !matches!(view.toks[j].kind, Kind::Punct(b'{' | b';')) {
            j = match view.toks[j].kind {
                Kind::Punct(b'(' | b'[') => tok_close(view.toks, j).unwrap_or(hi).min(hi).max(j + 1),
                Kind::Punct(b'<') => close_angle(view.toks, j, hi),
                _ => j + 1,
            };
        }
        if j < hi && view.punct(j, b'{') {
            let end = tok_close(view.toks, j).unwrap_or(hi).min(hi);
            if !cfg_test {
                let body = j + 1..end.saturating_sub(1);
                let canon = format!("{}::{fname}", self.scopes[scope].mpath);
                self.funcs.insert(canon, FuncDef { scope, file: view.file, body: body.clone() });
                self.scan_nested_statics(view, body.start, body.end, scope);
            }
            return Some(end);
        }
        Some((j + 1).min(hi))
    }

    fn scan_nested_statics(&mut self, view: &FileView<'_>, lo: usize, hi: usize, scope: usize) {
        let (mut k, mut cfg_test) = (lo, false);
        while k < hi {
            if let Some((end, test)) = skip_attr(view, k, hi) {
                cfg_test |= test;
                k = end;
                continue;
            }
            if cfg_test && view.punct(k, b'{') {
                cfg_test = false;
                k = tok_close(view.toks, k).unwrap_or(hi).min(hi).max(k + 1);
                continue;
            }
            if view.ident(k, "macro_rules") && k + 1 < hi && view.punct(k + 1, b'!') {
                cfg_test = false;
                k = skip_macro_rules(view, k, hi);
                continue;
            }
            if view.ident(k, "static")
                && let Some(after) = self.scan_static(view, k, hi, scope, cfg_test)
            {
                cfg_test = false;
                k = after;
                continue;
            }
            if view.punct(k, b';') {
                cfg_test = false;
            }
            k += 1;
        }
    }

    fn is_lock_path(&self, segs: &[String], scope: usize, types: &HashSet<String>) -> bool {
        if segs.last().is_some_and(|s| LOCK_PRIMITIVES.contains(&s.as_str())) {
            return true;
        }
        resolve_candidates(segs, &self.scopes[scope], &self.reexports).iter().any(|c| types.contains(c))
    }

    fn compute_lock_types(&self) -> HashSet<String> {
        let mut types = HashSet::new();
        loop {
            let mut added = false;
            for (canon, def) in &self.types {
                if !types.contains(canon)
                    && def.fields.iter().any(|p| self.is_lock_path(p, def.scope, &types))
                {
                    types.insert(canon.clone());
                    added = true;
                }
            }
            if !added {
                break;
            }
        }
        types
    }

    fn reach(&self, seeds: &[&str]) -> Reach {
        let mut r = Reach::default();
        let mut q = VecDeque::new();
        for &seed in seeds {
            if self.funcs.contains_key(seed) && r.funcs.insert(seed.to_string()) {
                q.push_back(seed.to_string());
            }
        }
        while let Some(cur) = q.pop_front() {
            let Some(def) = self.funcs.get(&cur) else { continue };
            let pf = &self.files[def.file];
            let view = FileView { rel: "", file: def.file, blank: &pf.lexed.0, toks: &pf.lexed.1 };
            self.visit_calls(&cur, &view, def.body.clone(), &self.scopes[def.scope], &mut r, &mut q);
        }
        r
    }

    fn visit_calls(
        &self,
        caller: &str,
        view: &FileView<'_>,
        body: std::ops::Range<usize>,
        scope: &Scope,
        r: &mut Reach,
        q: &mut VecDeque<String>,
    ) {
        let hi = body.end;
        for_each_path(view, body, |segs, j| {
            let mut j2 = j;
            if j2 + 2 < hi && view.punct(j2, b':') && view.punct(j2 + 1, b':') && view.punct(j2 + 2, b'<') {
                j2 = close_angle(view.toks, j2 + 2, hi);
            }
            if j2 < hi && view.punct(j2, b'(') {
                let after = tok_close(view.toks, j2).unwrap_or(hi).min(hi);
                let chained = chained_handle_method(view, after, hi) == Some(true);
                self.record_call(caller, segs, scope, chained, r, q);
            }
        });
    }

    fn record_call(
        &self,
        caller: &str,
        segs: &[String],
        scope: &Scope,
        chained: bool,
        r: &mut Reach,
        q: &mut VecDeque<String>,
    ) {
        for cand in resolve_candidates(segs, scope, &self.reexports) {
            if !self.funcs.contains_key(&cand) {
                continue;
            }
            r.callees.entry(caller.to_string()).or_default().push(cand.clone());
            if chained {
                r.chained_handle.insert(cand.clone());
            }
            if r.funcs.insert(cand.clone()) {
                q.push_back(cand);
            }
        }
    }

    fn collect_handled(&self, reach: &Reach) -> HashSet<String> {
        let mut has_handle = reach.chained_handle.clone();
        for f in &reach.funcs {
            let Some(def) = self.funcs.get(f) else { continue };
            let pf = &self.files[def.file];
            let view = FileView { rel: "", file: def.file, blank: &pf.lexed.0, toks: &pf.lexed.1 };
            if body_has_handle_method(&view, def.body.clone()) {
                has_handle.insert(f.clone());
            }
        }
        loop {
            let mut added = false;
            for (caller, targets) in &reach.callees {
                if !has_handle.contains(caller) && targets.iter().any(|t| has_handle.contains(t)) {
                    has_handle.insert(caller.clone());
                    added = true;
                }
            }
            if !added {
                break;
            }
        }
        let mut handled = HashSet::new();
        for f in &reach.funcs {
            let Some(def) = self.funcs.get(f) else { continue };
            let pf = &self.files[def.file];
            let view = FileView { rel: "", file: def.file, blank: &pf.lexed.0, toks: &pf.lexed.1 };
            let scope = &self.scopes[def.scope];
            self.collect_refs_in(&view, def.body.clone(), scope, has_handle.contains(f), &mut handled);
        }
        handled
    }

    fn collect_refs_in(
        &self,
        view: &FileView<'_>,
        body: std::ops::Range<usize>,
        scope: &Scope,
        fn_handles: bool,
        handled: &mut HashSet<String>,
    ) {
        let hi = body.end;
        for_each_path(view, body, |segs, j| {
            if chained_handle_method(view, j, hi).unwrap_or(fn_handles) {
                for cand in resolve_candidates(segs, scope, &self.reexports) {
                    handled.insert(cand);
                }
            }
        });
    }
}

fn advance_past_token(view: &FileView<'_>, k: usize, hi: usize, cfg_test: &mut bool) -> usize {
    if matches!(view.toks[k].kind, Kind::Punct(b'(' | b'[' | b'{')) {
        *cfg_test = false;
        return tok_close(view.toks, k).unwrap_or(hi).min(hi).max(k + 1);
    }
    if view.punct(k, b';') {
        *cfg_test = false;
    }
    k + 1
}

/// Every process-wide lock in `files` (`(path, source)`) is freed or acquired on a path reachable
/// from `fork.rs`'s real fork hooks (`child_reset` / `lock_all`).
#[cfg(test)]
fn lock_errors(files: &[(String, String)], fork: &str) -> (usize, Vec<String>) {
    lock_errors_with(None, files, fork)
}

fn lock_errors_with<S: AsRef<str>>(root: Option<&Path>, files: &[(String, S)], fork: &str) -> (usize, Vec<String>) {
    let mut ws = Workspace::default();
    let mut fork_seen = false;
    for (rel, src) in files {
        let abs = root.map(|r| r.join(rel));
        if rel.replace('\\', "/") == FORK_RS {
            fork_seen = true;
            ws.scan_file(abs.as_deref(), rel, fork);
        } else {
            ws.scan_file(abs.as_deref(), rel, src.as_ref());
        }
    }
    if !fork_seen {
        let abs = root.map(|r| r.join(FORK_RS));
        ws.scan_file(abs.as_deref(), FORK_RS, fork);
    }
    let mut errors = std::mem::take(&mut ws.lex_errors);
    let child_reach = ws.reach(&[FORK_CHILD_ROOT]);
    if !child_reach.funcs.contains(FORK_REGISTRY_FN) {
        errors.push(format!("{FORK_RS}: `{REGISTRY}` is missing or `child_reset` does not call it"));
    }
    let all_reach = ws.reach(&[FORK_CHILD_ROOT, FORK_LOCK_ROOT]);
    let handled = ws.collect_handled(&all_reach);
    let lock_types = ws.compute_lock_types();
    let mut n = 0;
    for st in &ws.statics {
        if st.type_paths.iter().any(|p| ws.is_lock_path(p, st.scope, &lock_types)) {
            n += 1;
            if !handled.contains(&st.canon) {
                errors.push(format!(
                    "{}:{}: process-wide lock `{}` has no reachable fork-child reset: register it in \
                     fork::free_gone_holders or reset it in an after-fork function reachable from fork.rs (D-22.38)",
                    st.rel, st.line, st.name
                ));
            }
        }
    }
    (n, errors)
}

/// `fork-locks` (static): no library lock a gone thread held stays held in a fork child.
pub fn fork_locks(root: &Path) -> Result<(), String> {
    let mut paths = Vec::new();
    let crates_dir = root.join("crates");
    for (p, _) in crate::repo_cache::read_dir_entries(&crates_dir)
        .ok_or_else(|| format!("cannot read {}", crates_dir.display()))?
        .iter()
    {
        rust_files(&p.join("src"), &mut paths);
    }
    paths.sort();
    let files: Vec<(String, Arc<str>)> = paths
        .iter()
        .filter_map(|p| Some((p.strip_prefix(root).unwrap_or(p).display().to_string(), crate::repo_cache::read_to_string(p).ok()?)))
        .collect();
    let fork = crate::repo_cache::read_to_string(&root.join(FORK_RS)).map_err(|e| format!("{FORK_RS}: {e}"))?;
    let (n, errors) = lock_errors_with(Some(root), &files, &fork);
    report("fork-locks", n, errors)
}

/// This module's checks of `cargo xtask static` (build.rs collects them; `static_list` sorts them by name).
pub(crate) const STATIC_CHECKS: &[(&str, crate::StaticCheck)] = &[
    ("fork-child-alloc", fork_child_alloc),
    ("fork-locks", fork_locks),
];

#[cfg(test)]
mod tests {
    use super::{check_file, lock_errors};

    // no spec clause: process-wide locks require a reachable fork-child reset (D-22.38)
    #[test]
    fn a_lock_without_a_fork_child_reset_is_red() {
        let fork = "fn other() {}\nfn free_gone_holders() { for l in [&crate::dirtree::POOL] { l.reset(); } }\n\
                    fn child_reset() { free_gone_holders(); }\n";
        let f = |rel: &str, src: &str| vec![(rel.to_string(), src.to_string())];
        let lock = "pub(crate) static POOL: RawMutex = RawMutex::new();\n";
        assert_eq!(lock_errors(&f("crates/boundary/src/dirtree.rs", lock), fork), (1, vec![]));
        // Named for another module, or a longer name: not registered.
        assert_eq!(lock_errors(&f("crates/boundary/src/stdio.rs", lock), fork).1.len(), 1);
        assert_eq!(lock_errors(&f("crates/boundary/src/dirtree.rs", &lock.replace("POOL", "POO")), fork).1.len(), 1);
        let spin = "pub static LOCK: crate::lock::SpinLock = SpinLock::new();\n";
        assert_eq!(lock_errors(&f("crates/legacy/src/intl.rs", spin), fork).1.len(), 1);
        // Wired from fork.rs: passes.
        let own = format!("{spin}pub fn after_fork_child() {{ LOCK.reset(); }}\n");
        let fork_intl = "fn free_gone_holders() { niji_legacy::intl::after_fork_child(); }\n\
                         fn child_reset() { free_gone_holders(); }\n";
        assert_eq!(lock_errors(&f("crates/legacy/src/intl.rs", &own), fork_intl), (1, vec![]));
        // A static of a struct that holds a lock is one too.
        let held = "pub struct Cursor {\n    lock: RawMutex,\n}\npub static PW: Cursor = Cursor::new();\n";
        assert_eq!(lock_errors(&f("crates/legacy/src/cursors.rs", held), fork).1.len(), 1);
        let fork_cur = "fn free_gone_holders() { niji_legacy::cursors::c(); }\n\
                        fn child_reset() { free_gone_holders(); }\n";
        assert_eq!(
            lock_errors(&f("crates/legacy/src/cursors.rs", &format!("{held}pub fn c() {{ PW.reset(); }}\n")), fork_cur),
            (1, vec![])
        );
        // A lock type with its group as a const generic, as a static and as a field.
        let grouped = "pub static LOCK: niji_rt::sync::GroupMutex<{ niji_rt::sync::group::INTL }> = \
                       GroupMutex::new();\n";
        assert_eq!(lock_errors(&f("crates/legacy/src/intl.rs", grouped), fork).1.len(), 1);
        let grouped_field = "pub struct Db {\n    lock: niji_rt::sync::GroupMutex<{ group::ACCOUNTING }>,\n}\n\
                             pub static DB: Db = Db::new();\n";
        let generic_field = "pub struct Registry<const G: u32 = 0> {\n    lock: niji_rt::sync::GroupMutex<G>,\n}\n\
                             pub static QUICK: Registry<{ group::QUICK_EXIT }> = Registry::new();\n";
        assert_eq!(lock_errors(&f("crates/boundary/src/process.rs", generic_field), fork).1.len(), 1);
        assert_eq!(lock_errors(&f("crates/legacy/src/accounting.rs", grouped_field), fork).1.len(), 1);
        // A `&'static` lock in a signature is no static, and accessor calls with const-generic return types work.
        let sig = format!(
            "{lock}pub(crate) fn dir_lock() -> &'static niji_rt::sync::GroupMutex<{{ group::DIRTREE }}> {{ &POOL }}\n"
        );
        let fork_acc = "fn lock_all() { crate::dirtree::dir_lock().lock_raw(); }\n\
                        fn free_gone_holders() {}\nfn child_reset() { free_gone_holders(); }\n";
        assert_eq!(lock_errors(&f("crates/boundary/src/dirtree.rs", &sig), fork_acc), (1, vec![]));
        // A registry the child reset does not call fails both registry check and reachability.
        let unwired_reg = lock_errors(
            &f("crates/boundary/src/dirtree.rs", lock),
            &fork.replace("{ free_gone_holders(); }", "{}"),
        );
        assert!(unwired_reg.1.iter().any(|e| e.contains("fn free_gone_holders")), "{unwired_reg:?}");
        assert!(unwired_reg.1.iter().any(|e| e.contains("`POOL`")), "{unwired_reg:?}");
    }

    // no spec clause: transitive nested lock wrappers (2-level, 3-level, generic, tuple, cross-module) are discovered
    #[test]
    fn transitive_nested_lock_wrappers_are_discovered() {
        let fork = "fn free_gone_holders() {}\nfn child_reset() { free_gone_holders(); }\n";
        // 2-level tuple wrapper Outer(Inner(RawMutex)) fails when unreset and passes when registered.
        let two_level = "pub struct Inner(RawMutex);\npub struct Outer(Inner);\n\
                         pub static TWO: Outer = Outer::new();\n";
        let files2 = vec![("crates/legacy/src/gai.rs".to_string(), two_level.to_string())];
        assert_eq!(lock_errors(&files2, fork).1.len(), 1);
        let fork2 = "fn free_gone_holders() { niji_legacy::gai::TWO.reset_lock(); }\n\
                     fn child_reset() { free_gone_holders(); }\n";
        assert_eq!(lock_errors(&files2, fork2), (1, vec![]));

        // 3-level nested wrapper Deep3 -> Deep2 -> Deep1 -> GroupMutex fails when unreset.
        let three_level = "\
            pub struct Deep1 { m: GroupMutex }\n\
            pub struct Deep2 { inner: Deep1 }\n\
            pub struct Deep3(Deep2);\n\
            pub static THREE: Deep3 = Deep3::new();\n";
        let files3 = vec![("crates/legacy/src/resolv_compat.rs".to_string(), three_level.to_string())];
        let (n3, e3) = lock_errors(&files3, fork);
        assert_eq!((n3, e3.len()), (1, 1));
        assert!(e3[0].contains("`THREE`"), "{e3:?}");

        // Cross-module generic wrapper (`Watched<T>` -> `GaiConf`), arrays, and tuples; references and
        // unrelated same-named structs in other modules are not falsely flagged.
        let nss = "pub struct Watched<T> { lock: GroupMutex, val: T }\n\
                   pub struct RefHolder { r: &'static RawMutex }\n\
                   pub static REF_HOLDER: RefHolder = RefHolder::new();\n";
        let gai = "use crate::nss::Watched;\npub struct GaiConf { file: Watched<u32> }\n\
                   pub static GAI_CONF: GaiConf = GaiConf::new();\n\
                   pub struct Pair { x: (u32, [GaiConf; 2]) }\n\
                   pub static PAIR: Pair = Pair::new();\n";
        let other = "pub struct GaiConf { pos: usize }\npub static UNRELATED: GaiConf = GaiConf { pos: 0 };\n";
        let files_cross = vec![
            ("crates/legacy/src/nss.rs".to_string(), nss.to_string()),
            ("crates/legacy/src/gai.rs".to_string(), gai.to_string()),
            ("crates/rt/src/unwind.rs".to_string(), other.to_string()),
        ];
        let (nc, ec) = lock_errors(&files_cross, fork);
        assert_eq!((nc, ec.len()), (2, 2), "{ec:?}");
        assert!(ec.iter().any(|e| e.contains("`GAI_CONF`")), "{ec:?}");
        assert!(ec.iter().any(|e| e.contains("`PAIR`")), "{ec:?}");
    }

    // no spec clause: uncalled after-fork helpers and non-reset references fail reachability
    #[test]
    fn uncalled_after_fork_helper_fails_reachability() {
        let fork = "fn other() { niji_legacy::printf_registry::after_fork_child(); }\n\
                    fn free_gone_holders() {}\n\
                    fn child_reset() { free_gone_holders(); }\n\
                    #[cfg(test)] mod tests { fn t() { niji_legacy::printf_registry::LOCK.reset(); } }\n";
        let reg = "pub static LOCK: crate::lock::SpinLock = SpinLock::new();\n\
                   pub fn after_fork_child() { LOCK.reset(); }\n\
                   #[cfg(test)] static TEST_ONLY: RawMutex = RawMutex::new();\n";
        let files = vec![("crates/legacy/src/printf_registry.rs".to_string(), reg.to_string())];
        let (n, errs) = lock_errors(&files, fork);
        assert_eq!((n, errs.len()), (1, 1), "{errs:?}");
        assert!(errs[0].contains("`LOCK`"), "{errs:?}");

        // A reachable helper that only inspects `is_locked()` without resetting still fails.
        let fork_inspect = "fn free_gone_holders() { niji_legacy::printf_registry::after_fork_child(); }\n\
                            fn child_reset() { free_gone_holders(); }\n";
        let reg_inspect = "pub static LOCK: crate::lock::SpinLock = SpinLock::new();\n\
                           pub fn after_fork_child() { let _ = LOCK.is_locked(); }\n";
        let files_inspect = vec![("crates/legacy/src/printf_registry.rs".to_string(), reg_inspect.to_string())];
        assert_eq!(lock_errors(&files_inspect, fork_inspect).1.len(), 1);
    }

    // no spec clause: multi-hop call chain reachable from fork.rs (including aliases and re-exports) passes
    #[test]
    fn multi_hop_call_chain_from_fork_passes() {
        let fork = "fn lock_all() { crate::heap::HEAP.lock_all(); }\n\
                    fn free_gone_holders() { crate::stdio::free_gone_holders(); }\n\
                    fn child_reset() { free_gone_holders(); crate::context::after_fork_child(); }\n";
        let stdio = "pub(crate) fn free_gone_holders() { crate::printf::free_gone_holders(); }\n";
        let printf = "use niji_legacy::printf_registry as reg;\n\
                      pub(crate) fn free_gone_holders() { reg::after_fork_child(); }\n";
        let reg = "pub static LOCK: crate::lock::SpinLock = SpinLock::new();\n\
                   pub fn after_fork_child() { LOCK.reset(); }\n";
        let heap = "pub struct Heap { m: RawMutex }\npub static HEAP: Heap = Heap::new();\n";
        let context = "mod registry {\n\
                           static LOCK: RawMutex = RawMutex::new();\n\
                           pub(crate) fn after_fork_child() { LOCK.reset(); }\n\
                       }\n\
                       pub(crate) use registry::after_fork_child;\n";
        let files = vec![
            ("crates/boundary/src/stdio.rs".to_string(), stdio.to_string()),
            ("crates/boundary/src/printf.rs".to_string(), printf.to_string()),
            ("crates/legacy/src/printf_registry.rs".to_string(), reg.to_string()),
            ("crates/boundary/src/heap.rs".to_string(), heap.to_string()),
            ("crates/boundary/src/context.rs".to_string(), context.to_string()),
        ];
        assert_eq!(lock_errors(&files, fork), (3, vec![]));

        // Dropping the middle hop breaks reachability for `printf_registry::LOCK`.
        let broken_stdio = "pub(crate) fn free_gone_holders() {}\n";
        let broken_files = vec![
            ("crates/boundary/src/stdio.rs".to_string(), broken_stdio.to_string()),
            ("crates/boundary/src/printf.rs".to_string(), printf.to_string()),
            ("crates/legacy/src/printf_registry.rs".to_string(), reg.to_string()),
            ("crates/boundary/src/heap.rs".to_string(), heap.to_string()),
            ("crates/boundary/src/context.rs".to_string(), context.to_string()),
        ];
        let (nb, eb) = lock_errors(&broken_files, fork);
        assert_eq!((nb, eb.len()), (3, 1), "{eb:?}");
        assert!(eb[0].contains("printf_registry.rs"), "{eb:?}");
    }

    // no spec clause: braced structs with Fn(...) -> R generic bounds and where clauses parse without swallowing items
    #[test]
    fn braced_struct_with_fn_bounds_and_where_clause_is_parsed() {
        let fork = "fn free_gone_holders() {}\nfn child_reset() { free_gone_holders(); }\n";
        let src = "\
            pub struct Who<R: FnOnce() -> u32, F: FnOnce() -> Option<u32>>\n\
            where\n\
                F: Fn(u32),\n\
            {\n\
                r: R,\n\
                f: F,\n\
            }\n\
            pub static AFTER: RawMutex = RawMutex::new();\n\
            pub struct Guarded<F: FnOnce() -> u32>\n\
            where\n\
                F: Fn(u32) -> Option<u32>,\n\
            {\n\
                lock: RawMutex,\n\
                cb: F,\n\
            }\n\
            pub static GUARDED: Guarded<fn() -> u32> = Guarded::new();\n\
            pub struct Marker {\n\
                p: core::marker::PhantomData<fn() -> RawMutex>,\n\
            }\n\
            pub static MARKER: Marker = Marker::new();\n";
        let files = vec![("crates/trust/src/trust.rs".to_string(), src.to_string())];
        let (n, errs) = lock_errors(&files, fork);
        assert_eq!((n, errs.len()), (2, 2), "{errs:?}");
        assert!(errs.iter().any(|e| e.contains("`AFTER`")), "{errs:?}");
        assert!(errs.iter().any(|e| e.contains("`GUARDED`")), "{errs:?}");
        assert!(!errs.iter().any(|e| e.contains("`MARKER`")), "{errs:?}");
    }

    #[test]
    fn a_planted_allocation_in_a_child_body_fails() {
        let clean = "fn aborts(body: fn(&CSys) -> i32) { selftest::in_child_quiet(body).unwrap(); }\n\
                     fn t() { let v = vec![1]; aborts(|_| { let b = [0u8; 4]; s::f(b.as_ptr()); 0 }); }\n";
        assert_eq!(check_file("x.rs", clean), Some(vec![]));
        let closure = clean.replace("let b = [0u8; 4];", "let b = vec![0u8; 4];");
        assert_eq!(check_file("x.rs", &closure).unwrap().len(), 1);
        let helper = "fn mk() -> Vec<u8> { b\"ab\".to_vec() }\nfn child(_: &CSys) -> i32 { mk().len() as i32 }\nfn t() { selftest::in_child(child).unwrap(); }\n";
        let e = check_file("x.rs", helper).unwrap();
        assert!(e.len() == 1 && e[0].contains("via mk()"), "{e:?}");
        let waived = helper.replace("{ b\"ab\"", "{ // fork-alloc-ok: test\n b\"ab\"");
        assert_eq!(check_file("x.rs", &waived), Some(vec![]));
        // A file's own re-executing `in_child` is not a raw fork.
        let reexec = "fn in_child(n: &str) -> bool { Command::new(n).status().is_ok() }\nfn t() { in_child(&format!(\"x\")); }\n";
        assert_eq!(check_file("x.rs", reexec), Some(vec![]));
    }
}
