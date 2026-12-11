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

/// `alloc-grant` (static check, D-22.38): `Alloc::assume` (the token's constructor) is
/// called in the library sources only by the allocator's own entries ([`GRANT_HOME`]); anywhere
/// else a function would mint the right to allocate instead of receiving it. Tests are free to.
pub fn alloc_grant(root: &Path) -> Result<(), String> {
    let mut files = Vec::new();
    let Ok(crates) = fs::read_dir(root.join("crates")) else { return Err("no crates/ directory".into()) };
    for c in crates.flatten() {
        rust_files(&c.path().join("src"), &mut files);
    }
    files.sort();
    let mut bad = Vec::new();
    let mut home = 0;
    for f in &files {
        let rel = f.strip_prefix(root).unwrap_or(f).to_string_lossy().replace('\\', "/");
        let src = fs::read_to_string(f).map_err(|e| format!("{rel}: {e}"))?;
        for (n, line) in strip(&src).lines().enumerate() {
            if line.contains("Alloc::assume(") {
                if rel == GRANT_HOME {
                    home += 1;
                } else if rel != "crates/rt/src/cap.rs" {
                    bad.push(format!("  {rel}:{}: Alloc::assume()", n + 1));
                }
            }
        }
    }
    if home == 0 {
        return Err(format!("alloc-grant: no `Alloc::assume()` in {GRANT_HOME}: the check cannot see the grant (renamed?)"));
    }
    if bad.is_empty() {
        println!("alloc-grant: the allocation token is made only in {GRANT_HOME}");
        Ok(())
    } else {
        Err(format!("allocation tokens made outside the allocator's entries (D-22.38): take an `Alloc<'_>` from the caller instead:\n{}", bad.join("\n")))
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
}
