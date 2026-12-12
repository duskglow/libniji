//! `mode-reads` (static check, D-22.38): the thread mode is read in one place.
//!
//! Whether the process certainly has one thread decides whether a lock or a counter needs a
//! LOCK-prefixed instruction. When each site asks for itself, a site can forget to ask (and pay
//! the atomic form for nothing), or ask the wrong question. The mode lives
//! in `niji_rt::thread::mode`: code takes it as a type parameter (`M: Mode`, read once with `now()`
//! or `with_mode!`), so the choice follows from the type. Outside that module, in the library
//! sources, the check counts two classes (comments and string literals do not count):
//!
//! * Plain reads ([`reads`]): a call of `alone()` / `lock_alone()` (any receiver or path), the
//!   private byte's old name `LOCK_ALONE`, a load of `__libc_single_threaded`
//!   (`SINGLE_THREADED.load`). The reads that predate the module are baselined per file in
//!   [`BASELINE`]: a file with more than its row (or a file without a row) is red, naming each
//!   read; a file with fewer is red too, so the row is lowered with the migration that removed
//!   the read (a ratchet, never raised).
//! * Claims ([`claims`]): `Alone::assume()` (the constructor tests use; in the library it would
//!   claim the mode without reading it) and a `bool` parameter, field or binding named for the
//!   mode (`alone: bool`, `single_threaded: bool`, ...: a lock primitive taking the mode as a
//!   `bool` would let a caller pick the plain form with a literal `true`, while one taking
//!   `M: Mode` needs an `Alone`). No baseline: any claim is red, in every file, so a migration
//!   cannot trade a removed plain read for one.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use crate::policy::{rust_files, strip};

/// The only file that may read the mode byte.
const HOME: &str = "crates/rt/src/thread/mode.rs";

/// The per-file baseline of plain reads: `path<TAB>reads`.
const BASELINE: &str = include_str!("mode_reads.tsv");

/// Whether byte `c` continues an identifier.
fn word(c: Option<u8>) -> bool {
    c.is_some_and(|c| c.is_ascii_alphanumeric() || c == b'_')
}

/// The plain mode reads in stripped source `s`: (line, token) for each.
pub fn reads(s: &str) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    for (n, line) in s.lines().enumerate() {
        let b = line.as_bytes();
        for (at, _) in line.match_indices("alone()") {
            let mut start = at;
            while start > 0 && word(Some(b[start - 1])) {
                start -= 1;
            }
            let ident = &line[start..at + 5];
            let defined = line[..start].trim_end().ends_with("fn");
            if !defined && (ident == "alone" || ident == "lock_alone") {
                out.push((n + 1, format!("{ident}()")));
            }
        }
        for tok in ["LOCK_ALONE", "SINGLE_THREADED.load", "__libc_single_threaded.load"] {
            for (at, _) in line.match_indices(tok) {
                let before = at.checked_sub(1).map(|i| b[i]);
                let after = b.get(at + tok.len()).copied();
                if !word(before) && (tok.ends_with(".load") || !word(after)) {
                    out.push((n + 1, tok.to_string()));
                }
            }
        }
    }
    out
}

/// The claims of the mode without a read in stripped source `s`: (line, token) for each
/// `Alone::assume(` and each `bool` named for the mode.
pub fn claims(s: &str) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    for (n, line) in s.lines().enumerate() {
        let b = line.as_bytes();
        for (at, _) in line.match_indices(": bool") {
            if word(b.get(at + 6).copied()) {
                continue;
            }
            let mut start = at;
            while start > 0 && word(Some(b[start - 1])) {
                start -= 1;
            }
            if mode_named(&line[start..at].to_ascii_lowercase()) {
                out.push((n + 1, format!("{}: bool", &line[start..at])));
            }
        }
        for (at, _) in line.match_indices("Alone::assume(") {
            if !word(at.checked_sub(1).map(|i| b[i])) {
                out.push((n + 1, "Alone::assume(".to_string()));
            }
        }
    }
    out
}

/// Whether a `bool` parameter, field or binding named `name` (lowercased) carries the thread
/// mode: a lock primitive that takes the mode as a `bool` lets a caller pick the plain form with
/// a literal `true`, without an `Alone`.
fn mode_named(name: &str) -> bool {
    name.contains("alone") || ["single_thread", "one_thread", "multi_thread"].iter().any(|w| name.contains(w)) || name == "single" || name == "threaded"
}

fn baseline() -> Result<BTreeMap<String, usize>, String> {
    let mut m = BTreeMap::new();
    for (i, line) in BASELINE.lines().enumerate() {
        if line.starts_with('#') || line.trim().is_empty() {
            continue;
        }
        let (path, count) = line.split_once('\t').ok_or_else(|| format!("mode_reads.tsv:{}: not `path<TAB>reads`", i + 1))?;
        let count = count.trim().parse::<usize>().map_err(|e| format!("mode_reads.tsv:{}: {e}", i + 1))?;
        if m.insert(path.to_string(), count).is_some() {
            return Err(format!("mode_reads.tsv:{}: {path} listed twice", i + 1));
        }
    }
    Ok(m)
}

/// The check over library sources `files` (`(path relative to the root, source)`), with the plain
/// reads baselined by `base`: the problems, one entry each; `seen` gets each file's plain reads.
fn check(files: &[(String, String)], base: &BTreeMap<String, usize>, seen: &mut BTreeMap<String, usize>) -> Vec<String> {
    let mut bad = Vec::new();
    for (rel, src) in files {
        if rel == HOME {
            continue;
        }
        let src = strip(src);
        let found = reads(&src);
        let allowed = base.get(rel).copied().unwrap_or(0);
        if found.len() > allowed {
            let sites: Vec<String> = found.iter().map(|(l, t)| format!("  {rel}:{l}: {t}")).collect();
            bad.push(format!("{rel}: {} plain thread-mode reads, baseline {allowed}; take the mode as a type (`M: Mode` from `niji_rt::thread::mode::now()` or `niji_rt::with_mode!`) instead:\n{}", found.len(), sites.join("\n")));
        } else if found.len() < allowed {
            bad.push(format!("{rel}: {} plain thread-mode reads, baseline {allowed}: lower its row in xtask/src/mode_reads.tsv to {}", found.len(), found.len()));
        }
        if !found.is_empty() {
            seen.insert(rel.clone(), found.len());
        }
        let claimed = claims(&src);
        if !claimed.is_empty() {
            let sites: Vec<String> = claimed.iter().map(|(l, t)| format!("  {rel}:{l}: {t} (the mode claimed without a read)")).collect();
            bad.push(format!("{rel}: {} thread-mode claims, none allowed (no baseline); take the mode as a type (`M: Mode` from `niji_rt::thread::mode::now()` or `niji_rt::with_mode!`), never a `bool` or `Alone::assume()`:\n{}", claimed.len(), sites.join("\n")));
        }
    }
    for (path, n) in base {
        if !seen.contains_key(path) && *n > 0 && !files.iter().any(|(rel, _)| rel == path) {
            bad.push(format!("{path}: baselined with {n} reads but gone: remove its row from xtask/src/mode_reads.tsv"));
        }
    }
    bad
}

/// The check.
pub fn static_check(root: &Path) -> Result<(), String> {
    let base = baseline()?;
    let mut paths = Vec::new();
    let Ok(crates) = fs::read_dir(root.join("crates")) else { return Err("no crates/ directory".into()) };
    for c in crates.flatten() {
        rust_files(&c.path().join("src"), &mut paths);
    }
    paths.sort();
    let mut files = Vec::new();
    for f in &paths {
        let rel = f.strip_prefix(root).unwrap_or(f).to_string_lossy().replace('\\', "/");
        let src = fs::read_to_string(f).map_err(|e| format!("{rel}: {e}"))?;
        files.push((rel, src));
    }
    let mut seen = BTreeMap::new();
    let bad = check(&files, &base, &mut seen);
    if bad.is_empty() {
        let total: usize = seen.values().sum();
        println!("mode-reads: {total} baselined plain thread-mode reads in {} files, none new; no thread-mode claims", seen.len());
        Ok(())
    } else {
        Err(format!("thread-mode reads outside niji_rt::thread::mode (D-22.38):\n{}", bad.join("\n")))
    }
}

/// The only library source that may make an allocation token (`niji_rt::cap::Alloc`).
const GRANT_HOME: &str = "crates/boundary/src/heap.rs";

/// The token's type, whose `assume` is its constructor.
const CAP: &str = "crates/rt/src/cap.rs";

/// The crate whose sources can name [`GRANT_HOME`]'s `grant` (it is `pub(crate)`).
const GRANT_CRATE: &str = "crates/boundary/src/";

/// The one form in which code outside [`GRANT_HOME`] may name `grant`: a direct call.
const GRANT_CALL: &str = "heap::grant()";

/// The entry macros whose bodies may call [`GRANT_CALL`].
const ENTRY_MACROS: &[&str] = &["export!", "internal_entry!"];

/// The async-signal-safe entries, as `crates/core/tests/as_safety.rs` names them (checked there at
/// run time), and the entries that create a `fork` child: none may take the right to allocate.
const AS_SAFE_LIST: &str = "crates/core/tests/as_safety.rs";
const NO_GRANT_ENTRIES: &[&str] = &["fork", "__libc_fork", "_Fork", "vfork", "__vfork"];

/// The loader before relocation: no grant anywhere under these.
const NO_GRANT_DIRS: &[&str] = &["crates/boundary/src/ld/", "crates/boundary/src/ld.rs"];

/// The grants outside an entry's body, each with why the function may allocate.
const GRANT_SITES: &[(&str, &str, &str)] = &[
    ("crates/boundary/src/stdio.rs", "parts", "a standard stream's slot, made at its first use by any stream operation"),
    ("crates/boundary/src/printf.rs", "custom", "a registered printf conversion (a trait method of the printf family)"),
    ("crates/boundary/src/stacks.rs", "service_main", "a thread the library started"),
    ("crates/boundary/src/timer.rs", "helper_main", "a thread the library started"),
    ("crates/boundary/src/mqueue.rs", "service", "a thread the library started"),
    ("crates/boundary/src/aio.rs", "worker_main", "a thread the library started"),
    ("crates/boundary/src/aio.rs", "helper_main", "a thread the library started"),
];

/// The byte offset of the bracket closing the one opened at `open` (or the end).
fn close_at(b: &[u8], open: usize) -> usize {
    let mut depth = 0i32;
    for (i, &c) in b.iter().enumerate().skip(open) {
        match c {
            b'{' => depth += 1,
            b'}' => {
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

/// Whether `c` can be part of an identifier.
fn ident_byte(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

/// The byte offsets at which `word` stands in `s` as a whole identifier.
fn idents(s: &str, word: &str) -> Vec<usize> {
    let b = s.as_bytes();
    s.match_indices(word)
        .map(|(i, _)| i)
        .filter(|&i| (i == 0 || !ident_byte(b[i - 1])) && !b.get(i + word.len()).is_some_and(|&c| ident_byte(c)))
        .collect()
}

/// The spans of the bodies of the functions named `name` in `s` (a declaration has none): from
/// the first `{` after the name outside parentheses and brackets to its closing bracket.
fn fn_bodies(s: &str, name: &str) -> Vec<(usize, usize)> {
    let b = s.as_bytes();
    let mut spans = Vec::new();
    for i in idents(s, name).into_iter().filter(|&i| s[..i].ends_with("fn ")) {
        let mut depth = 0i32;
        for (j, &c) in b.iter().enumerate().skip(i) {
            match c {
                b'(' | b'[' => depth += 1,
                b')' | b']' => depth -= 1,
                b';' if depth == 0 => break,
                b'{' if depth == 0 => {
                    spans.push((j, close_at(b, j)));
                    break;
                }
                _ => {}
            }
        }
    }
    spans
}

/// The async-signal-safe entry names of [`AS_SAFE_LIST`] (lines `("name", ...`).
fn as_safe_names(root: &Path) -> Result<Vec<String>, String> {
    let src = fs::read_to_string(root.join(AS_SAFE_LIST)).map_err(|e| format!("{AS_SAFE_LIST}: {e}"))?;
    let names: Vec<String> = src.lines().filter_map(|l| l.trim_start().strip_prefix("(\"")).filter_map(|l| l.split_once('"')).map(|(n, _)| n.to_string()).collect();
    if names.len() < 50 {
        return Err(format!("alloc-grant: only {} entries read from {AS_SAFE_LIST} (format changed?)", names.len()));
    }
    Ok(names)
}

/// What [`grant_check`] found.
#[derive(Default)]
struct Grants {
    bad: Vec<String>,
    /// `Alloc::assume` in [`GRANT_HOME`].
    home: usize,
    grants: usize,
    /// The [`GRANT_SITES`] rows (file, function) holding a grant.
    sites: std::collections::BTreeSet<(String, String)>,
}

/// [`alloc_grant`] over the library sources `files` (path, source), by identifier, never by a
/// call's text alone: the identifier `assume` stands only in its definitions and as `Alloc::assume`
/// in [`GRANT_HOME`]; in [`GRANT_CRATE`] the identifier `grant` only in the form [`GRANT_CALL`]
/// (so an import, a rename, a glob import's bare `grant()` or a function value is red), and only
/// inside an allowed entry's body or a [`GRANT_SITES`] function's body.
fn grant_check(files: &[(String, String)], as_safe: &[String]) -> Grants {
    let mut g = Grants::default();
    for (rel, src) in files {
        let s = strip(src);
        let b = s.as_bytes();
        let line = |i: usize| s[..i].matches('\n').count() + 1;
        for i in idents(&s, "assume") {
            if rel == GRANT_HOME {
                g.home += usize::from(s[..i].ends_with("Alloc::"));
            } else if !((rel == CAP || rel == HOME) && (s[..i].ends_with("fn ") || s[..i].ends_with("Alone::"))) {
                g.bad.push(format!("  {rel}:{}: `assume`: only {GRANT_HOME} makes an allocation token (`Alloc::assume()`, under that name)", line(i)));
            }
        }
        if rel == GRANT_HOME || !rel.starts_with(GRANT_CRATE) {
            continue;
        }
        let named = idents(&s, "grant");
        if named.is_empty() {
            continue;
        }
        // The entry bodies of this file: (start, end, the entry's name).
        let mut entries = Vec::new();
        for m in ENTRY_MACROS {
            let mut from = 0;
            while let Some(i) = s[from..].find(m).map(|i| i + from) {
                from = i + m.len();
                let Some(open) = s[from..].find('{').map(|o| o + from) else { break };
                let end = close_at(b, open);
                let body = &s[open..end];
                let name: String = body.find("fn ").map_or(String::new(), |k| body[k + 3..].chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect());
                entries.push((open, end, name));
            }
        }
        let sites: Vec<(&str, usize, usize)> = GRANT_SITES.iter().filter(|(r, _, _)| r == rel).flat_map(|(_, n, _)| fn_bodies(&s, n).into_iter().map(move |(a, e)| (*n, a, e))).collect();
        for i in named {
            let start = i.saturating_sub(GRANT_CALL.len() - "grant()".len());
            if !(s[start..].starts_with(GRANT_CALL) && (start == 0 || !ident_byte(b[start - 1]))) {
                g.bad.push(format!("  {rel}:{}: `grant` named other than as the call `{GRANT_CALL}` (an import, a rename or a function value hands out tokens unchecked)", line(i)));
                continue;
            }
            g.grants += 1;
            let in_entry = entries.iter().find(|(a, e, _)| *a < i && i < *e);
            let why = if NO_GRANT_DIRS.iter().any(|d| rel.starts_with(d)) {
                Some("the loader".to_string())
            } else if let Some((_, _, name)) = in_entry {
                if NO_GRANT_ENTRIES.contains(&name.as_str()) {
                    Some(format!("`{name}` creates a fork child"))
                } else if as_safe.iter().any(|a| a == name) {
                    Some(format!("`{name}` is async-signal-safe ({AS_SAFE_LIST})"))
                } else {
                    None
                }
            } else if let Some((n, _, _)) = sites.iter().find(|(_, a, e)| *a < i && i < *e) {
                g.sites.insert((rel.clone(), n.to_string()));
                None
            } else {
                Some("not in an entry's body nor in a GRANT_SITES function's body: take an `Alloc<'_>` from the caller".to_string())
            };
            if let Some(why) = why {
                g.bad.push(format!("  {rel}:{}: {GRANT_CALL}: {why}", line(i)));
            }
        }
    }
    g
}

/// `alloc-grant` (static check, D-22.38): only [`GRANT_HOME`] makes an allocation token, and code
/// elsewhere gets one only from [`GRANT_CALL`] in the body of an entry ([`ENTRY_MACROS`]) that is
/// not async-signal-safe, does not create a `fork` child and is not the loader's, or in a reasoned
/// [`GRANT_SITES`] function ([`grant_check`]). Everything else allocates only with a token its
/// caller passed, so a function no entry handed one cannot allocate through the heap's entries.
/// Tests are free to make tokens.
pub fn alloc_grant(root: &Path) -> Result<(), String> {
    let mut paths = Vec::new();
    let Ok(crates) = fs::read_dir(root.join("crates")) else { return Err("no crates/ directory".into()) };
    for c in crates.flatten() {
        rust_files(&c.path().join("src"), &mut paths);
    }
    paths.sort();
    let as_safe = as_safe_names(root)?;
    let mut files = Vec::new();
    for f in &paths {
        let rel = f.strip_prefix(root).unwrap_or(f).to_string_lossy().replace('\\', "/");
        let src = fs::read_to_string(f).map_err(|e| format!("{rel}: {e}"))?;
        files.push((rel, src));
    }
    let mut g = grant_check(&files, &as_safe);
    if g.home == 0 {
        return Err(format!("alloc-grant: no `Alloc::assume()` in {GRANT_HOME}: the check cannot see the grant (renamed?)"));
    }
    for (r, n, _) in GRANT_SITES {
        if !g.sites.contains(&(r.to_string(), n.to_string())) {
            g.bad.push(format!("  {r}: GRANT_SITES row `{n}` grants nothing any more: delete the row"));
        }
    }
    if g.bad.is_empty() {
        println!("alloc-grant: the allocation token is made only in {GRANT_HOME}; {} grants, all in entries or GRANT_SITES ({} async-signal-safe entries barred)", g.grants, as_safe.len());
        Ok(())
    } else {
        Err(format!("allocation tokens made outside the allocator's entries (D-22.38):\n{}", g.bad.join("\n")))
    }
}

/// This module's checks of `cargo xtask static` (build.rs collects them; `static_list` sorts them by name).
pub(crate) const STATIC_CHECKS: &[(&str, crate::StaticCheck)] = &[
    ("alloc-grant", alloc_grant),
    ("mode-reads", static_check),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_each_form() {
        // no spec clause: D-22.38; each plain read form counts once, definitions and the typed
        // readers do not; Alone::assume is a claim, not a read.
        let s = "fn alone() -> bool { x }\nif crate::thread::alone() || c.alone() {}\nlock_alone();\nm.lock_alone(a);\ntry_lock_alone(x)\nstatic LOCK_ALONE: u8;\nSINGLE_THREADED.load(Acquire); SINGLE_THREADED.store(0);\nmode::now(); with_mode!(m => f(m));\nf(mode::Alone::assume()); NotAlone::assume();\n";
        assert_eq!(reads(s), vec![(2, "alone()".into()), (2, "alone()".into()), (3, "lock_alone()".into()), (6, "LOCK_ALONE".into()), (7, "SINGLE_THREADED.load".into())]);
        assert_eq!(claims(s), vec![(9, "Alone::assume(".into())]);
    }

    #[test]
    fn finds_the_mode_carried_as_a_bool() {
        // no spec clause: D-22.38; a bool named for the thread mode (a parameter, a field, a
        // binding) is a claim, other bools and the typed form are not.
        let s = "pub fn try_lock_alone(&self, alone: bool) -> bool {\nstruct C { single_threaded: bool, quote: bool, single: bool }\nfn init(&self, kind: u32, shared: bool, single_quote: bool) {}\nlet is_alone: bool = x; let y: bool_t;\npub fn try_lock_mode<M: Mode>(&self, _m: M) -> bool {\n";
        assert_eq!(claims(s), vec![(1, "alone: bool".into()), (2, "single_threaded: bool".into()), (2, "single: bool".into()), (4, "is_alone: bool".into())]);
        assert!(reads(s).is_empty());
    }

    #[test]
    fn a_baselined_file_cannot_trade_a_read_for_a_claim() {
        // no spec clause: D-22.38; in a file baselined with 2 plain reads, replacing one read by
        // a mode bool or by Alone::assume() keeps the file's total and is still red; the mode's
        // own module may do both.
        let base: BTreeMap<String, usize> = [("crates/boundary/src/x.rs".to_string(), 2)].into_iter().collect();
        let file = |src: &str| vec![("crates/boundary/src/x.rs".to_string(), src.to_string())];
        let ok = "fn a() { if alone() {} }\nfn b() { if alone() {} }\n";
        assert!(check(&file(ok), &base, &mut BTreeMap::new()).is_empty());
        for traded in ["fn a() { if alone() {} }\nfn b(alone: bool) { if alone {} }\n", "fn a() { if alone() {} }\nfn b() { let m = Alone::assume(); }\n"] {
            let bad = check(&file(traded), &base, &mut BTreeMap::new());
            assert!(bad.iter().any(|e| e.contains("crates/boundary/src/x.rs:2:") && e.contains("(the mode claimed without a read)")), "{traded}: {bad:?}");
        }
        let home = vec![(HOME.to_string(), "pub fn start(single: bool) {}\nAlone::assume()\n".to_string())];
        assert!(check(&home, &BTreeMap::new(), &mut BTreeMap::new()).is_empty());
    }

    #[test]
    fn baseline_parses() {
        // no spec clause: the committed baseline is well-formed.
        assert!(!baseline().unwrap().is_empty());
    }

    /// The alloc-grant problems for one library source `src` at `rel`.
    fn grant_bad(rel: &str, src: &str) -> Vec<String> {
        let as_safe = vec!["close".to_string()];
        grant_check(&[(rel.to_string(), src.to_string())], &as_safe).bad
    }

    #[test]
    fn a_grant_is_counted_only_as_a_direct_call_in_an_allowed_body() {
        // no spec clause: D-22.38; a grant in an entry's body or a GRANT_SITES function's body is
        // allowed, in an async-signal-safe entry or elsewhere it is red.
        let ok = "export! { fn malloc(n: usize) -> u8 { crate::heap::grant(); 0 } }\nfn parts(x: [u8; 2]) { let a = heap::grant(); }\n";
        assert_eq!(grant_bad("crates/boundary/src/stdio.rs", ok), Vec::<String>::new());
        let g = grant_check(&[("crates/boundary/src/stdio.rs".to_string(), ok.to_string())], &[]);
        assert_eq!((g.grants, g.sites.len()), (2, 1));
        let bad = grant_bad("crates/boundary/src/x.rs", "export! { fn close(fd: i32) -> i32 { crate::heap::grant(); 0 } }\nfn helper() { heap::grant(); }\n");
        assert!(bad[0].contains("x.rs:1:") && bad[0].contains("async-signal-safe"), "{bad:?}");
        assert!(bad[1].contains("x.rs:2:") && bad[1].contains("take an `Alloc<'_>`"), "{bad:?}");
    }

    #[test]
    fn a_grant_named_any_other_way_is_red() {
        // no spec clause: D-22.38; an import (plain, in a group, renamed), a glob import's bare
        // call, a module alias, a function value and a macro argument each name `grant` without
        // the checked call, so each is red at its line.
        for src in [
            "use crate::heap::grant;\nfn child_reset() { let a = grant(); }\n",
            "use crate::heap::{self, grant};\nfn child_reset() {}\n",
            "use crate::heap::grant as g;\nfn child_reset() { g(); }\n",
            "use crate::heap::*;\nfn child_reset() { let a = grant(); }\n",
            "use crate::heap as h;\nfn child_reset() { let a = h::grant(); }\n",
            "fn child_reset() {}\nexport! { fn malloc() { let f = heap::grant; } }\n",
            "fn child_reset() {}\nfn f() { tok!(grant); }\n",
            "fn child_reset() {}\nfn f() { myheap::grant(); }\n",
        ] {
            let bad = grant_bad("crates/boundary/src/fork.rs", src);
            assert!(bad.iter().any(|e| e.contains("fork.rs:") && e.contains("named other than as the call")), "{src}: {bad:?}");
        }
    }

    #[test]
    fn an_initialiser_after_a_grant_site_is_not_in_it() {
        // no spec clause: D-22.38; a grant in a static's or const's initialiser after a
        // GRANT_SITES function, or after its declaration without a body, is outside its body.
        for src in [
            "fn parts() -> u8 { 0 }\nstatic T: Alloc<'static> = crate::heap::grant();\n",
            "fn parts() -> u8 { 0 }\nconst T: Alloc<'static> = heap::grant();\n",
            "trait P { fn parts(&self); }\nstatic T: Alloc<'static> = heap::grant();\n",
        ] {
            let bad = grant_bad("crates/boundary/src/stdio.rs", src);
            assert!(bad.len() == 1 && bad[0].contains("stdio.rs:2:"), "{src}: {bad:?}");
        }
    }

    #[test]
    fn the_token_is_made_only_by_its_constructor_in_the_heap() {
        // no spec clause: D-22.38; `Alloc::assume` (called, as a value, or renamed) outside heap.rs
        // is red; its definition and the thread mode's are not; heap.rs's call is counted.
        for src in ["fn f() { Alloc::assume(); }\n", "fn f() { let a = Alloc::assume; }\n", "use niji_rt::cap::Alloc as T;\nfn f() { T::assume(); }\n"] {
            assert_eq!(grant_bad("crates/boundary/src/x.rs", src).len(), 1, "{src}");
        }
        assert!(grant_bad(CAP, "impl Alloc<'_> { pub const fn assume() -> Alloc<'static> { x } }\n").is_empty());
        assert!(grant_bad(HOME, "pub const fn assume() -> Alone { x }\nlet m = Alone::assume();\n").is_empty());
        assert_eq!(grant_bad(CAP, "fn f() { Alloc::assume(); }\n").len(), 1);
        let g = grant_check(&[(GRANT_HOME.to_string(), "const A: Alloc<'static> = Alloc::assume();\npub(crate) const fn grant() -> Alloc<'static> { A }\n".to_string())], &[]);
        assert_eq!((g.home, g.bad.len()), (1, 0));
    }
}
