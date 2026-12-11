//! The waste checks (PRECHECK-WASTE-CHECKS): three patterns of PERF-PATTERN-AUDIT that a check can see, so a branch
//! adding a new instance fails before review. The instruction counts of `cargo xtask bench` cannot see them: their
//! inputs are short, and one locked operation is one instruction.
//!
//! 1. `measure-sites` (static check, pattern a, a whole-input measure): every call of an unbounded reader in
//!    `crates/boundary/src` ([`READERS`]: `strz`, `strz_opt`, `strz_mut*`, `wcsz*`, `strz::len`, `CText::text_at`)
//!    has a line in [`SITES`]: `file<TAB>function<TAB>reader<TAB>reason`, one line per call (lines are matched as a
//!    multiset on file, enclosing function and reader, so a moved line keeps its entry and a second call in the same
//!    function needs a second line). The reason says why the function needs the whole input ("strdup: copies the
//!    whole string"); a known instance reads `INSTANCE: <brief id>` until its fixing brief removes the measure; the
//!    lines in place before this check read `SEED: ...` (no reason written yet). A call with no line, or a line with
//!    no call left, is red. Exempt: `strz.rs` (it defines the readers), items under `#[cfg(test)]` or a
//!    `#[cfg(...)]` that needs `feature = "selftest"`, and the block of `if cfg!(feature = "selftest"...) {`.
//!    The same check keeps the tail rows complete: every export (`extern "C" fn`) holding a reader call is named by a
//!    `tail` row of [`LIMITS`] or by a `norow` line with its reason, so a new parsing export without a row fails.
//! 2. `waste-counts` tail rows (precheck; patterns a, b and f): [`PROGRAM`] linked against `target/niji/libc.a`
//!    counts user-mode instructions per call with a tail of T = 0 and T = 4000 units after the head the result
//!    needs; T = 4000 minus T = 0 (the slope) must not exceed the row's limit in [`LIMITS`] by more than
//!    [`TAIL_SLACK_ABS`] + [`TAIL_SLACK_REL`] of it. The limits start at the measured values (PRECHECK-WASTE-CHECKS);
//!    a fixing brief lowers its rows (to the reference's slope + 2, `cargo xtask waste-counts --reference`).
//! 3. `waste-counts` locked rows (pattern d): the same program counts a raw locked-operation event per call of the
//!    fixed single-thread rows ([`lock_event`]: AMD event 0x25 unit masks 0x04 and 0x08, Intel MEM_INST_RETIRED /
//!    MEM_UOPS_RETIRED.LOCK_LOADS), after a calibration row of exactly one locked add, which must read
//!    1.00 +- [`CALIB_TOL`]; otherwise this part is skipped with the reason "no locked-op counter" (a NOTE). A row
//!    whose count exceeds its limit by more than [`LOCK_SLACK`] is red.
//!
//! The counted part runs on built products (`cargo xtask so` first, which its product cache makes a copy when the
//! products of the tree were built before). A pass is stored under a key over everything the counts depend on
//! ([`counts_key`]: the products, the program, the limits, the checker, the compiler and the CPU), so precheck
//! counts again only when one of them changed; `NIJI_WASTE_CACHE=0` always counts, the CI train (`NIJI_TRAIN`) too.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;

/// The reason list of the measure sites.
pub(crate) const SITES: &str = "bench/waste/measure-sites.tsv";
/// The rows' limits and the exports without a row.
pub(crate) const LIMITS: &str = "bench/waste/limits.tsv";
/// The counted program.
pub(crate) const PROGRAM: &str = "bench/waste/tailcost.c";
/// The scanned sources.
const SCOPE: &str = "crates/boundary/src";
/// The module that defines the readers (its own calls are the readers' composition, not uses).
const DEFINES: &str = "crates/boundary/src/strz.rs";
/// The unbounded readers by the name called (the kind recorded in [`SITES`]).
const READERS: &[(&str, &str)] = &[
    ("strz", "strz"),
    ("strz_opt", "strz_opt"),
    ("strz_mut", "strz_mut"),
    ("strz_mut_z", "strz_mut"),
    ("strz_mut_or_empty", "strz_mut"),
    ("wcsz", "wcsz"),
    ("wcsz_mut", "wcsz"),
    ("text_at", "text_at"),
];
/// A tail row may grow by this many instructions per call plus [`TAIL_SLACK_REL`] of its limit.
pub(crate) const TAIL_SLACK_ABS: f64 = 16.0;
pub(crate) const TAIL_SLACK_REL: f64 = 0.01;
/// A locked row may read this much above its limit (counts are whole operations per call or halves of them).
pub(crate) const LOCK_SLACK: f64 = 0.25;
/// The calibration row (one locked add per call) must read 1.00 within this.
pub(crate) const CALIB_TOL: f64 = 0.05;
/// Where passes are stored.
const VERDICTS: &str = "target/waste-verdicts";
const MAGIC: &str = "niji waste verdict 1";

/// One call of an unbounded reader.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Site {
    pub file: String,
    pub line: usize,
    pub func: String,
    /// The innermost enclosing `extern "C" fn`, if any.
    pub export: Option<String>,
    pub reader: &'static str,
}

/// `line` without comments, string and character literal contents (`block` carries an open `/* */` across lines).
fn code_of(line: &str, block: &mut bool) -> String {
    let b: Vec<char> = line.chars().collect();
    let mut o = String::with_capacity(line.len());
    let mut i = 0;
    while i < b.len() {
        if *block {
            if b[i] == '*' && b.get(i + 1) == Some(&'/') {
                *block = false;
                i += 2;
            } else {
                i += 1;
            }
            continue;
        }
        match b[i] {
            '/' if b.get(i + 1) == Some(&'/') => break,
            '/' if b.get(i + 1) == Some(&'*') => {
                *block = true;
                i += 2;
            }
            '"' => {
                o.push('"');
                i += 1;
                while i < b.len() && b[i] != '"' {
                    i += if b[i] == '\\' { 2 } else { 1 };
                }
                o.push('"');
                i += 1;
            }
            '\'' if b.get(i + 1) == Some(&'\\') => {
                // An escaped character literal: up to its closing quote.
                i += 2;
                while i < b.len() && b[i] != '\'' {
                    i += 1;
                }
                o.push_str("' '");
                i += 1;
            }
            '\'' if b.get(i + 2) == Some(&'\'') => {
                o.push_str("' '");
                i += 3;
            }
            c => {
                o.push(c);
                i += 1;
            }
        }
    }
    o
}

/// Whether an attribute or condition (raw text) holds only for the self-test build or the unit tests.
fn test_only(raw: &str) -> bool {
    let selftest = raw.contains("feature = \"selftest\"") && !raw.contains("not(feature = \"selftest\")");
    selftest || raw.contains("#[cfg(test)]")
}

/// The identifier ending just before byte `end` of `s`, and the text before it.
fn ident_before(s: &str, end: usize) -> (&str, &str) {
    let start = s[..end].rfind(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).map_or(0, |p| p + 1);
    (&s[start..end], &s[..start])
}

/// The reader calls on one line of code.
fn readers_in(code: &str) -> Vec<&'static str> {
    let mut out = Vec::new();
    for (p, _) in code.match_indices('(') {
        let (id, before) = ident_before(code, p);
        if id.is_empty() || before.trim_end().ends_with("fn") {
            continue;
        }
        if id == "len" && before.ends_with("strz::") {
            out.push("strz::len");
        } else if let Some((_, kind)) = READERS.iter().find(|(n, _)| *n == id) {
            out.push(kind);
        }
    }
    out
}

/// The name after the first `fn ` of a line of code.
fn fn_name(code: &str) -> Option<String> {
    let mut rest = code;
    while let Some(p) = rest.find("fn ") {
        let ok_before = p == 0 || !rest[..p].ends_with(|c: char| c.is_ascii_alphanumeric() || c == '_');
        let name: String = rest[p + 3..].trim_start().chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
        if ok_before && !name.is_empty() {
            return Some(name);
        }
        rest = &rest[p + 3..];
    }
    None
}

/// Every reader call of one source file (`rel` its path from the workspace root).
pub(crate) fn scan(rel: &str, text: &str) -> Vec<Site> {
    let mut out = Vec::new();
    let mut block = false;
    let mut depth: i64 = 0;
    // (name, depth outside its body, extern "C")
    let mut fns: Vec<(String, i64, bool)> = Vec::new();
    let mut pending_fn: Option<(String, bool)> = None;
    let mut exempt: Option<i64> = None;
    let mut pending_exempt = false;
    for (i, raw) in text.lines().enumerate() {
        let code = code_of(raw, &mut block);
        let trimmed = code.trim();
        let before = depth;
        let opens = code.matches('{').count() as i64;
        let closes = code.matches('}').count() as i64;
        depth += opens - closes;
        if let Some(d) = exempt {
            if depth <= d {
                exempt = None;
                while fns.last().is_some_and(|f| depth <= f.1) {
                    fns.pop();
                }
            }
            continue;
        }
        if trimmed.is_empty() {
            continue;
        }
        let raw_t = raw.trim_start();
        if raw_t.starts_with("#[") || raw_t.starts_with("#![") {
            if test_only(raw_t) {
                pending_exempt = true;
            }
            if trimmed.ends_with(']') {
                continue;
            }
        }
        let cfg_block = raw.contains("if cfg!(") && !raw.contains("!cfg!(") && test_only(raw);
        if pending_exempt || cfg_block {
            pending_exempt = false;
            if depth > before {
                exempt = Some(before);
            }
            continue;
        }
        if let Some(name) = fn_name(&code) {
            pending_fn = Some((name, raw.contains("extern \"C\" fn")));
        }
        if let Some((name, ext)) = pending_fn.take() {
            if code.contains('{') {
                fns.push((name, before, ext));
            } else if !trimmed.ends_with(';') {
                pending_fn = Some((name, ext));
            }
        }
        if rel != DEFINES {
            for reader in readers_in(&code) {
                let func = fns.last().map_or("?".to_string(), |f| f.0.clone());
                let export = fns.iter().rev().find(|f| f.2).map(|f| f.0.clone());
                out.push(Site { file: rel.to_string(), line: i + 1, func, export, reader });
            }
        }
        while fns.last().is_some_and(|f| depth <= f.1) {
            fns.pop();
        }
    }
    out
}

/// Every reader call of the tree, in file and line order.
pub(crate) fn tree_sites(root: &Path) -> Result<Vec<Site>, String> {
    let mut files = Vec::new();
    collect_rs(&root.join(SCOPE), &mut files)?;
    files.sort();
    let mut out = Vec::new();
    for f in files {
        let rel = f.strip_prefix(root).map_err(|e| e.to_string())?.to_string_lossy().into_owned();
        let text = std::fs::read_to_string(&f).map_err(|e| format!("{rel}: {e}"))?;
        out.extend(scan(&rel, &text));
    }
    Ok(out)
}

fn collect_rs(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    for e in std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))? {
        let p = e.map_err(|e| e.to_string())?.path();
        if p.is_dir() {
            collect_rs(&p, out)?;
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
    Ok(())
}

/// A reason line of [`SITES`].
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Reason {
    pub file: String,
    pub func: String,
    pub reader: String,
    pub reason: String,
}

/// Why a reason text is not one (`None`: it is).
fn reason_problem(r: &str) -> Option<&'static str> {
    if r.trim().len() < 8 {
        return Some("a reason is a sentence of what the function needs from the whole input (8 characters or more)");
    }
    if let Some(id) = r.strip_prefix("INSTANCE: ") {
        let id = id.split_whitespace().next().unwrap_or("");
        if id.is_empty() || !id.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '-') {
            return Some("`INSTANCE: <brief id>` names the fixing brief's id (upper case, digits, dashes)");
        }
    }
    None
}

/// The lines of [`SITES`]; a malformed line is an error naming it.
pub(crate) fn parse_sites(text: &str) -> Result<Vec<Reason>, Vec<String>> {
    let mut out = Vec::new();
    let mut bad = Vec::new();
    for (i, l) in text.lines().enumerate() {
        if l.trim().is_empty() || l.starts_with('#') {
            continue;
        }
        let f: Vec<&str> = l.split('\t').collect();
        if f.len() != 4 {
            bad.push(format!("{SITES}:{}: not `file<TAB>function<TAB>reader<TAB>reason`", i + 1));
            continue;
        }
        if !READERS.iter().any(|(_, k)| *k == f[2]) && f[2] != "strz::len" {
            bad.push(format!("{SITES}:{}: `{}` is not a reader kind (strz, strz_opt, strz_mut, wcsz, strz::len, text_at)", i + 1, f[2]));
            continue;
        }
        if let Some(why) = reason_problem(f[3]) {
            bad.push(format!("{SITES}:{}: {why}", i + 1));
            continue;
        }
        out.push(Reason { file: f[0].into(), func: f[1].into(), reader: f[2].into(), reason: f[3].into() });
    }
    if bad.is_empty() { Ok(out) } else { Err(bad) }
}

/// The calls without a reason line and the lines without a call (multiset on file, function and reader).
pub(crate) fn match_sites<'a>(sites: &'a [Site], reasons: &'a [Reason]) -> (Vec<&'a Site>, Vec<&'a Reason>) {
    let mut want: BTreeMap<(&str, &str, &str), Vec<&Site>> = BTreeMap::new();
    for s in sites {
        want.entry((s.file.as_str(), s.func.as_str(), s.reader)).or_default().push(s);
    }
    let mut have: BTreeMap<(&str, &str, &str), Vec<&Reason>> = BTreeMap::new();
    for r in reasons {
        have.entry((r.file.as_str(), r.func.as_str(), r.reader.as_str())).or_default().push(r);
    }
    let mut new = Vec::new();
    let mut stale = Vec::new();
    for (k, s) in &want {
        let n = have.get(k).map_or(0, Vec::len);
        if s.len() > n {
            // Which of the calls is new cannot be told: name the ones past the listed count.
            new.extend(s[n..].iter().copied());
        }
    }
    for (k, r) in &have {
        let n = want.get(k).map_or(0, Vec::len);
        if r.len() > n {
            stale.extend(r[n..].iter().copied());
        }
    }
    (new, stale)
}

/// A line of [`LIMITS`].
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Limit {
    /// `tail<TAB>row<TAB>slope limit<TAB>exports covered (comma separated)`
    Tail { row: String, limit: f64, exports: Vec<String> },
    /// `lock<TAB>row<TAB>count limit`
    Lock { row: String, limit: f64 },
    /// `norow<TAB>export<TAB>reason`
    NoRow { export: String, reason: String },
}

pub(crate) fn parse_limits(text: &str) -> Result<Vec<Limit>, Vec<String>> {
    let mut out = Vec::new();
    let mut bad = Vec::new();
    let mut seen = BTreeSet::new();
    for (i, l) in text.lines().enumerate() {
        if l.trim().is_empty() || l.starts_with('#') {
            continue;
        }
        let f: Vec<&str> = l.split('\t').collect();
        let at = format!("{LIMITS}:{}", i + 1);
        let num = |s: &str| s.parse::<f64>().ok().filter(|v| v.is_finite() && *v >= -1e6);
        let item = match (f.first().copied(), f.len()) {
            (Some("tail"), 4) => num(f[2]).map(|limit| Limit::Tail { row: f[1].into(), limit, exports: f[3].split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty() && s != "-").collect() }),
            (Some("lock"), 3) => num(f[2]).map(|limit| Limit::Lock { row: f[1].into(), limit }),
            (Some("norow"), 3) if reason_problem(f[2]).is_none() => Some(Limit::NoRow { export: f[1].into(), reason: f[2].into() }),
            _ => None,
        };
        match item {
            Some(it) => {
                let key = match &it {
                    Limit::Tail { row, .. } => format!("tail {row}"),
                    Limit::Lock { row, .. } => format!("lock {row}"),
                    Limit::NoRow { export, .. } => format!("norow {export}"),
                };
                if !seen.insert(key.clone()) {
                    bad.push(format!("{at}: a second `{key}` line"));
                }
                out.push(it);
            }
            None => bad.push(format!("{at}: not `tail<TAB>row<TAB>limit<TAB>exports`, `lock<TAB>row<TAB>limit` or `norow<TAB>export<TAB>reason` (a reason of 8 characters or more)")),
        }
    }
    if bad.is_empty() { Ok(out) } else { Err(bad) }
}

/// The exports holding a reader call that no tail row names and no `norow` line excuses, and the `norow` lines
/// whose export holds none.
pub(crate) fn row_coverage(sites: &[Site], limits: &[Limit]) -> (BTreeSet<String>, BTreeSet<String>) {
    let parsing: BTreeSet<String> = sites.iter().filter_map(|s| s.export.clone()).collect();
    let mut covered = BTreeSet::new();
    let mut norow = BTreeSet::new();
    for l in limits {
        match l {
            Limit::Tail { exports, .. } => covered.extend(exports.iter().cloned()),
            Limit::NoRow { export, .. } => {
                norow.insert(export.clone());
            }
            Limit::Lock { .. } => {}
        }
    }
    let missing = parsing.iter().filter(|e| !covered.contains(*e) && !norow.contains(*e)).cloned().collect();
    let stale = norow.iter().filter(|e| !parsing.contains(*e) || covered.contains(*e)).cloned().collect();
    (missing, stale)
}

/// The run-time constructors a value known when the program is built must not reach: each scans or copies, and
/// returns an error, that `niji_kernel::kpath!` settles when it is built (docs/plans/EFFICIENT-BY-CONSTRUCTION-DESIGN-ANALYSIS.md).
/// `KStrBuf` stands for `KStrBuf::new` and `KStrBuf::<N>::new`.
const LITERAL_CTORS: [&str; 4] = ["from_nul_terminated", "from_nul_free_terminated", "KPathBuf::new", "KStrBuf"];
/// Files exempt from [`literal_sites`]: the run-time constructors' own tests, which feed them malformed literals.
const LITERAL_CTOR_EXEMPT: [&str; 1] = ["crates/kernel/tests/kernel_types.rs"];
/// The file defining `KStr::lit`, the one place it may be named outside a `const { }` block.
const LIT_HOME: &str = "crates/kernel/src/path.rs";

/// Whether a call's argument text is known when the program is built: a byte-string literal (`b".."`, `br".."`,
/// `&b".."[..]`) or a constant (a path whose last segment is `UPPER_CASE`, such as `PATH_LOG` or `acct::UTMP`).
fn built_arg(arg: &str) -> bool {
    let a = arg.trim_start();
    let a = a.strip_prefix('&').unwrap_or(a).trim_start();
    if a.starts_with("b\"") || a.starts_with("br\"") || a.starts_with("br#") {
        return true;
    }
    let path: String = a.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == ':').collect();
    let last = path.rsplit("::").next().unwrap_or("");
    let after = a.get(path.len()..).unwrap_or("").trim_start();
    last.starts_with(|c: char| c.is_ascii_uppercase())
        && last.len() > 1
        && last.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
        && after.starts_with([')', ',', '['])
}

/// The run-time constructor a line of code hands a literal or a constant to, if any (comment lines hold none).
/// A call wrapped after its `(` is matched when the caller joins the next line on.
fn literal_ctor(line: &str) -> Option<&'static str> {
    let l = line.trim_start();
    if l.starts_with("//") {
        return None;
    }
    LITERAL_CTORS.into_iter().find(|c| {
        l.match_indices(c).any(|(i, _)| {
            let rest = l.get(i + c.len()..).unwrap_or("");
            let rest = match *c {
                "KStrBuf" => {
                    let r = rest.strip_prefix("::").unwrap_or("");
                    let r = if r.starts_with('<') { r.split_once(">::").map_or("", |(_, r)| r) } else { r };
                    r.strip_prefix("new").unwrap_or("")
                }
                _ => rest,
            };
            rest.strip_prefix('(').is_some_and(built_arg)
        })
    })
}

/// Whether a line calls `KStr::lit` outside a `const { }` block or a `const`/`static` item's initialiser (at run
/// time it would scan, and panic on a malformed slice); `kpath!` is the form that keeps it constant.
fn runtime_lit(line: &str) -> bool {
    let l = line.trim_start();
    let item = l.strip_prefix("pub ").unwrap_or(l);
    if item.starts_with("const ") || item.starts_with("static ") {
        return false;
    }
    let in_const = |before: &str| before.trim_end_matches(|c: char| c.is_ascii_alphanumeric() || "_:$".contains(c)).trim_end().ends_with("const {");
    !l.starts_with("//") && l.match_indices("KStr::lit(").any(|(i, _)| !in_const(l.get(..i).unwrap_or("")))
}

/// A function that builds a `KStr` (or buffer) with a run-time constructor from one of its parameters: calling
/// it on a literal or a constant hides the literal from [`literal_ctor`].
struct Wrapper {
    name: String,
    /// 1-based line of its `fn`.
    line: usize,
    /// A parameter typed `&'static`: only data fixed when the program is built reaches it, so the wrapper itself
    /// is the run-time build `kpath!` replaces.
    takes_static: bool,
}

/// The wrappers `lines` (one file) defines: a `fn` whose body hands a parameter, as the whole argument, to a
/// run-time constructor. The body ends where the brace depth returns to that of its `fn` line.
fn wrappers(lines: &[&str]) -> Vec<Wrapper> {
    let mut out = Vec::new();
    for (n, line) in lines.iter().enumerate() {
        let l = line.trim_start();
        if l.starts_with("//") {
            continue;
        }
        let Some(at) = l.find("fn ").filter(|&i| i == 0 || l.as_bytes()[i - 1] == b' ') else { continue };
        let rest = &l[at + 3..];
        let name: String = rest.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
        if name.is_empty() {
            continue;
        }
        // The signature up to its `{` (or `;`), on up to six lines.
        let mut sig = String::new();
        let mut end = n;
        for (k, s) in lines.iter().enumerate().skip(n).take(6) {
            sig.push_str(s.trim());
            end = k;
            if s.contains('{') || s.trim_end().ends_with(';') {
                break;
            }
        }
        let Some(params) = sig.split_once('(').and_then(|(_, p)| p.split_once(')')).map(|(p, _)| p.to_owned()) else { continue };
        let names: Vec<&str> = params.split(',').filter_map(|p| p.split_once(':').map(|(n, _)| n.trim().trim_start_matches("mut ").trim())).filter(|n| !n.is_empty()).collect();
        if names.is_empty() || !sig.contains('{') {
            continue;
        }
        let mut depth = 0i32;
        let mut hands = false;
        for (k, s) in lines.iter().enumerate().skip(n) {
            depth += s.matches('{').count() as i32 - s.matches('}').count() as i32;
            let body = if k == n { s.get(s.find(&*name).unwrap_or(0) + name.len()..).unwrap_or("") } else { s };
            hands |= LITERAL_CTORS.iter().any(|c| {
                body.match_indices(c).any(|(i, _)| {
                    let r = body.get(i + c.len()..).unwrap_or("");
                    let r = if *c == "KStrBuf" { r.split_once("new").map_or("", |(_, r)| r) } else { r };
                    r.strip_prefix('(').is_some_and(|a| {
                        let a = a.trim_start().trim_start_matches('&').trim_start();
                        names.iter().any(|p| a.strip_prefix(p).is_some_and(|t| t.trim_start().starts_with([')', ','])))
                    })
                })
            });
            if k >= end && depth <= 0 {
                break;
            }
        }
        if hands {
            out.push(Wrapper { name, line: n + 1, takes_static: params.contains("&'static") });
        }
    }
    out
}

/// The wrapper (of `ws`) a line of code hands a literal or a constant to, if any.
fn wrapper_call<'w>(line: &str, ws: &'w [Wrapper]) -> Option<&'w str> {
    let l = line.trim_start();
    if l.starts_with("//") {
        return None;
    }
    ws.iter().map(|w| w.name.as_str()).find(|w| {
        l.match_indices(w).any(|(i, _)| {
            let before = l.get(..i).unwrap_or("");
            let fresh = !before.ends_with(|c: char| c.is_ascii_alphanumeric() || c == '_') && !before.ends_with("fn ");
            fresh && l.get(i + w.len()..).unwrap_or("").strip_prefix('(').is_some_and(built_arg)
        })
    })
}

/// `line` with `next` joined on when a call is wrapped after its `(`, so its argument is matched.
fn call_text<'a>(line: &'a str, next: Option<&str>) -> std::borrow::Cow<'a, str> {
    match next {
        Some(next) if line.trim_end().ends_with('(') => format!("{}{}", line.trim_end(), next.trim_start()).into(),
        _ => line.into(),
    }
}

/// Every line of the tree (all crates) handing a literal or a constant to a run-time `KStr`/`KStrBuf`/`KPathBuf`
/// constructor, or calling `KStr::lit` at run time: `niji_kernel::kpath!("..")` builds the same value when the
/// program is built.
fn literal_sites(root: &Path) -> Result<Vec<String>, String> {
    let mut files = Vec::new();
    collect_rs(&root.join("crates"), &mut files)?;
    files.sort();
    let mut errors = Vec::new();
    for f in &files {
        let rel = f.strip_prefix(root).unwrap_or(f).to_string_lossy().into_owned();
        if LITERAL_CTOR_EXEMPT.contains(&rel.as_str()) {
            continue;
        }
        let src = std::fs::read_to_string(f).map_err(|e| format!("{rel}: {e}"))?;
        let lines: Vec<&str> = src.lines().collect();
        let ws = wrappers(&lines);
        for w in ws.iter().filter(|w| w.takes_static) {
            errors.push(format!("{rel}:{}: `{}` builds a KStr from `&'static` data at run time: use `niji_kernel::kpath!(\"..\")` at its callers", w.line, w.name));
        }
        for (n, line) in lines.iter().enumerate() {
            let text = call_text(line, lines.get(n + 1).copied());
            if let Some(c) = literal_ctor(&text) {
                errors.push(format!("{rel}:{}: `{c}` on a literal or constant: use `niji_kernel::kpath!(\"..\")` (checked when built)", n + 1));
            }
            if let Some(w) = wrapper_call(&text, &ws) {
                errors.push(format!("{rel}:{}: `{w}` (a run-time KStr constructor wrapper) on a literal or constant: use `niji_kernel::kpath!(\"..\")`", n + 1));
            }
            if rel != LIT_HOME && runtime_lit(line) {
                errors.push(format!("{rel}:{}: `KStr::lit` at run time: use `niji_kernel::kpath!(\"..\")`", n + 1));
            }
        }
    }
    Ok(errors)
}

/// `cargo xtask static` step `measure-sites`.
pub fn static_check(root: &Path) -> Result<(), String> {
    let sites = tree_sites(root)?;
    let mut red = Vec::new();
    let reasons = match parse_sites(&std::fs::read_to_string(root.join(SITES)).map_err(|e| format!("{SITES}: {e}"))?) {
        Ok(r) => r,
        Err(bad) => return Err(bad.join("\n")),
    };
    let limits = match parse_limits(&std::fs::read_to_string(root.join(LIMITS)).map_err(|e| format!("{LIMITS}: {e}"))?) {
        Ok(l) => l,
        Err(bad) => return Err(bad.join("\n")),
    };
    let (new, stale) = match_sites(&sites, &reasons);
    for s in &new {
        red.push(format!("{}:{}: `{}` measures its whole input in `{}` with no reason line; add to {SITES}:\n\t{}\t{}\t{}\t<what {} needs from the whole input, e.g. `strdup: copies the whole string`>\n\tor read only what the result needs (a bounded head or a cursor)", s.file, s.line, s.reader, s.func, s.file, s.func, s.reader, s.func));
    }
    for r in &stale {
        red.push(format!("{SITES}: `{}\t{}\t{}` names a call the tree no longer has: remove the line", r.file, r.func, r.reader));
    }
    let literals = literal_sites(root)?;
    red.extend(literals.iter().cloned());
    let (missing, stale_norow) = row_coverage(&sites, &limits);
    for e in &missing {
        red.push(format!("export `{e}` reads a whole C string but has no tail row: add a row to {PROGRAM} and a `tail` line naming `{e}` in {LIMITS} (or a `norow<TAB>{e}<TAB><reason>` line: why its cost cannot depend on input past what it needs)"));
    }
    for e in &stale_norow {
        red.push(format!("{LIMITS}: `norow {e}`: the export holds no reader call or a tail row names it: remove the line"));
    }
    if red.is_empty() {
        println!("measure-sites: {} reader calls, each with a reason line; every parsing export has a tail row or a reason; no literal or constant reaches a run-time KStr constructor", sites.len());
        Ok(())
    } else {
        Err(red.join("\n"))
    }
}

/// The raw locked-operation event of this CPU (`perf_event_attr.config`, type RAW), or why there is none.
pub(crate) fn lock_event(cpuinfo: &str) -> Result<(u64, &'static str), String> {
    let vendor = cpuinfo.lines().find_map(|l| l.strip_prefix("vendor_id")).map(|v| v.trim_start_matches([' ', '\t', ':']).trim()).unwrap_or("");
    match vendor {
        // AMD Retired Lock Instructions: event 0x25, unit masks 0x04 and 0x08 (both forms of a locked operation).
        "AuthenticAMD" | "HygonGenuine" => Ok((0x0c25, "AMD event 0x25 umask 0x0c")),
        // Intel MEM_INST_RETIRED.LOCK_LOADS (MEM_UOPS_RETIRED.LOCK_LOADS before Skylake): event 0xd0 umask 0x21.
        "GenuineIntel" => Ok((0x21d0, "Intel event 0xd0 umask 0x21 (LOCK_LOADS)")),
        v => Err(format!("no locked-op counter: CPU vendor `{v}` has no known event")),
    }
}

/// The counted program's output: tail rows (row -> (T = 0, T = 4000)), calibration and locked rows.
#[derive(Debug, Default)]
pub(crate) struct Counts {
    pub tail: BTreeMap<String, (f64, f64)>,
    pub calib: Option<f64>,
    pub lock: BTreeMap<String, f64>,
}

pub(crate) fn parse_counts(text: &str, into: &mut Counts) -> Result<(), String> {
    for l in text.lines() {
        let f: Vec<&str> = l.split('\t').collect();
        let num = |s: &str| s.parse::<f64>().map_err(|_| format!("tailcost: bad number in `{l}`"));
        match f.as_slice() {
            ["tail", row, t, v] => {
                let e = into.tail.entry(row.to_string()).or_insert((f64::NAN, f64::NAN));
                match *t {
                    "0" => e.0 = num(v)?,
                    "4000" => e.1 = num(v)?,
                    _ => return Err(format!("tailcost: unknown tail in `{l}`")),
                }
            }
            ["calib", v] => into.calib = Some(num(v)?),
            ["lock", row, v] => {
                into.lock.insert(row.to_string(), num(v)?);
            }
            _ => return Err(format!("tailcost: unknown line `{l}`")),
        }
    }
    Ok(())
}

/// The verdict of the counts against the limits: (red, notes, ok summary).
pub(crate) fn judge(c: &Counts, limits: &[Limit], lock_skip: Option<&str>) -> (Vec<String>, Vec<String>, String) {
    let mut red = Vec::new();
    let mut notes = Vec::new();
    let mut tail_rows = BTreeSet::new();
    let mut lock_rows = BTreeSet::new();
    for l in limits {
        match l {
            Limit::Tail { row, limit, .. } => {
                tail_rows.insert(row.clone());
                match c.tail.get(row) {
                    None => red.push(format!("tail row `{row}` has a limit but {PROGRAM} counts no such row: remove the line or restore the row")),
                    Some((a, b)) if !(a.is_finite() && b.is_finite()) => red.push(format!("tail row `{row}`: the program printed only one of T = 0 and T = 4000")),
                    Some((a, b)) => {
                        let slope = b - a;
                        let allowed = limit + TAIL_SLACK_ABS + TAIL_SLACK_REL * limit.abs();
                        if slope > allowed {
                            red.push(format!("tail row `{row}`: {slope:.1} instructions per call more at T = 4000 than at T = 0 ({a:.1} -> {b:.1}), over its limit {limit} (+{TAIL_SLACK_ABS} +{}%): the change reads input past what the result needs (pattern a/b/f, PERF-PATTERN-AUDIT INVENTORY.md)", TAIL_SLACK_REL * 100.0));
                        }
                    }
                }
            }
            Limit::Lock { row, limit } => {
                lock_rows.insert(row.clone());
                if lock_skip.is_some() {
                    continue;
                }
                match c.lock.get(row) {
                    None => red.push(format!("locked row `{row}` has a limit but {PROGRAM} counts no such row")),
                    Some(v) if *v > limit + LOCK_SLACK => red.push(format!("locked row `{row}`: {v:.2} locked operations per call, over its limit {limit} (+{LOCK_SLACK}): a single-thread path takes a lock or an atomic (pattern d; take the thread mode where the lock is)")),
                    Some(_) => {}
                }
            }
            Limit::NoRow { .. } => {}
        }
    }
    for row in c.tail.keys().filter(|r| !tail_rows.contains(*r)) {
        red.push(format!("tail row `{row}` of {PROGRAM} has no limit: add `tail<TAB>{row}<TAB><today's slope>\t<exports it covers>` to {LIMITS}"));
    }
    if lock_skip.is_none() {
        for row in c.lock.keys().filter(|r| !lock_rows.contains(*r)) {
            red.push(format!("locked row `{row}` of {PROGRAM} has no limit: add `lock<TAB>{row}<TAB><today's count>` to {LIMITS}"));
        }
    }
    if let Some(why) = lock_skip {
        notes.push(format!("locked rows skipped: {why}"));
    }
    let ok = format!("{} tail rows within their limits; {}", tail_rows.len(), if lock_skip.is_some() { "locked rows skipped".to_string() } else { format!("{} locked rows within their limits (calibration {:.2})", lock_rows.len(), c.calib.unwrap_or(f64::NAN)) });
    (red, notes, ok)
}

/// Why the locked rows cannot be judged with this calibration reading (`None`: they can).
pub(crate) fn calib_problem(calib: Option<f64>) -> Option<String> {
    match calib {
        Some(v) if (v - 1.0).abs() <= CALIB_TOL => None,
        Some(v) => Some(format!("no locked-op counter: the calibration row (one locked add per call) reads {v:.2}, not 1.00 +- {CALIB_TOL}")),
        None => Some("no locked-op counter: the calibration row printed nothing".into()),
    }
}

fn sha_file(p: &Path) -> Result<String, String> {
    crate::sha256::sha256_files(Path::new("/"), &[p.to_string_lossy().trim_start_matches('/').to_string()])?.into_iter().next().ok_or_else(|| format!("{}: no sum", p.display()))
}

fn tool_text(cmd: &str, args: &[&str]) -> String {
    Command::new(cmd).args(args).output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default()
}

/// The CPU model and vendor lines (the counts are per CPU).
fn cpu_lines() -> String {
    let info = std::fs::read_to_string("/proc/cpuinfo").unwrap_or_default();
    info.lines().filter(|l| l.starts_with("vendor_id") || l.starts_with("model name") || l.starts_with("cpu family") || l.starts_with("model\t")).take(4).collect::<Vec<_>>().join("\n")
}

/// The key of a stored pass: the products the program links, the program, the limits, the checker, the compiler
/// and the CPU.
pub(crate) fn counts_key(root: &Path, cc: &str) -> Result<String, String> {
    let mut lines = Vec::new();
    for rel in ["target/niji/libc.a", "target/niji/niji-crt1.o", PROGRAM, LIMITS] {
        lines.push(format!("{rel} {}", sha_file(&root.join(rel))?));
    }
    let exe = std::env::current_exe().map_err(|e| format!("the checker: {e}"))?;
    lines.push(format!("xtask {}", sha_file(&exe)?));
    lines.push(format!("cc {cc} {}", tool_text(cc, &["--version"]).lines().next().unwrap_or("")));
    lines.push(cpu_lines());
    crate::sha256::sha256_text(&lines.join("\n"))
}

fn read_pass(path: &Path, key: &str) -> Option<Vec<String>> {
    let text = std::fs::read_to_string(path).ok()?;
    let (body, sum) = text.strip_suffix('\n')?.rsplit_once("\nsum ")?;
    if crate::sha256::sha256_text(body).ok()? != sum {
        return None;
    }
    let mut it = body.lines();
    if it.next()? != MAGIC || it.next()? != format!("key {key}") {
        return None;
    }
    let lines: Vec<String> = it.map(str::to_string).collect();
    if lines.is_empty() { None } else { Some(lines) }
}

fn store_pass(path: &Path, key: &str, lines: &[String]) -> Result<(), String> {
    let body = format!("{MAGIC}\nkey {key}\n{}", lines.iter().map(|l| l.replace('\n', " ")).collect::<Vec<_>>().join("\n"));
    let sum = crate::sha256::sha256_text(&body)?;
    let dir = path.parent().ok_or("no directory")?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let tmp = dir.join(format!(".{key}.{}", std::process::id()));
    std::fs::write(&tmp, format!("{body}\nsum {sum}\n")).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())
}

/// Build the counted program: against libniji's products (`reference` false) or the host C library.
fn build(root: &Path, cc: &str, reference: bool) -> Result<PathBuf, String> {
    let dir = root.join("target/waste");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let exe = dir.join(if reference { "tailcost-reference" } else { "tailcost-niji" });
    let mut cmd = Command::new(cc);
    cmd.args(["-std=gnu17", "-O1", "-fno-builtin", "-o"]).arg(&exe);
    if reference {
        cmd.arg(root.join(PROGRAM));
    } else {
        let n = root.join("target/niji");
        cmd.args(["-static", "-nostdlib", "-Wl,--gc-sections"]).arg(n.join("niji-crt1.o")).arg(root.join(PROGRAM)).arg(n.join("libc.a")).arg("-lgcc");
    }
    let o = cmd.output().map_err(|e| format!("{cc}: {e}"))?;
    if !o.status.success() {
        return Err(format!("building {PROGRAM} failed: {}", String::from_utf8_lossy(&o.stderr).lines().take(6).collect::<Vec<_>>().join(" | ")));
    }
    Ok(exe)
}

/// Run the program; `Ok(None)`: no counter (exit 2).
fn run_program(exe: &Path, args: &[String]) -> Result<Option<String>, String> {
    let o = Command::new(exe).args(args).output().map_err(|e| format!("{}: {e}", exe.display()))?;
    match o.status.code() {
        Some(0) => Ok(Some(String::from_utf8_lossy(&o.stdout).into_owned())),
        Some(2) => Ok(None),
        _ => Err(format!("{} {}: {} ({})", exe.display(), args.join(" "), o.status, String::from_utf8_lossy(&o.stderr).trim())),
    }
}

/// Count both parts with `exe`: the counts and why the locked rows are skipped (if they are).
fn count(exe: &Path) -> Result<(Counts, Option<String>), String> {
    let mut c = Counts::default();
    let tail = run_program(exe, &["tail".into()])?.ok_or("no instruction counter (perf_event_open failed): the tail rows cannot be counted here")?;
    parse_counts(&tail, &mut c)?;
    let skip = match lock_event(&std::fs::read_to_string("/proc/cpuinfo").unwrap_or_default()) {
        Err(e) => Some(e),
        Ok((ev, _)) => match run_program(exe, &["lock".into(), format!("{ev:x}")])? {
            None => Some(format!("no locked-op counter: raw event {ev:#x} cannot be opened here")),
            Some(t) => {
                parse_counts(&t, &mut c)?;
                calib_problem(c.calib)
            }
        },
    };
    Ok((c, skip))
}

/// The outcome of the counted check.
pub(crate) struct CountsVerdict {
    pub red: Vec<String>,
    pub notes: Vec<String>,
    pub ok: String,
}

/// The counted check (precheck `waste-counts`): products, then a stored pass or a count.
pub(crate) fn counts_check(root: &Path) -> Result<CountsVerdict, String> {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let log = root.join("target/waste-so.log");
    std::fs::create_dir_all(root.join("target")).map_err(|e| e.to_string())?;
    let f = std::fs::File::create(&log).map_err(|e| format!("{}: {e}", log.display()))?;
    let st = Command::new(&cargo).current_dir(root).args(["xtask", "so"]).stdout(f.try_clone().map_err(|e| e.to_string())?).stderr(f).status().map_err(|e| format!("cargo xtask so: {e}"))?;
    if !st.success() {
        return Err(format!("`cargo xtask so` failed ({st}; its output: {})", log.display()));
    }
    let limits = parse_limits(&std::fs::read_to_string(root.join(LIMITS)).map_err(|e| format!("{LIMITS}: {e}"))?).map_err(|b| b.join("; "))?;
    let cc = std::env::var("CC").unwrap_or_else(|_| "cc".into());
    let env = |k: &str| std::env::var(k).ok();
    let use_cache = !env("NIJI_TRAIN").is_some_and(|v| !v.is_empty() && v != "0") && env("NIJI_WASTE_CACHE").is_none_or(|v| v != "0");
    let key = if use_cache { counts_key(root, &cc).ok() } else { None };
    if let Some(k) = &key
        && let Some(lines) = read_pass(&root.join(VERDICTS).join(k), k)
    {
        let (ok, notes) = lines.split_first().map(|(a, b)| (a.clone(), b.to_vec())).unwrap_or_default();
        return Ok(CountsVerdict { red: vec![], notes, ok: format!("{ok} (stored pass {}, NIJI_WASTE_CACHE=0 counts again)", &k[..12]) });
    }
    let exe = build(root, &cc, false)?;
    let (c, skip) = count(&exe)?;
    let (red, notes, ok) = judge(&c, &limits, skip.as_deref());
    if red.is_empty()
        && let Some(k) = &key
    {
        let mut lines = vec![ok.clone()];
        lines.extend(notes.iter().cloned());
        let _ = store_pass(&root.join(VERDICTS).join(k), k, &lines);
    }
    Ok(CountsVerdict { red, notes, ok })
}

/// `cargo xtask waste-counts [--reference]`: the table of counts against the limits (libniji's built products; with
/// `--reference` also the host C library's, the slopes a fixing brief aims for). Exit status: the check's.
pub fn main(root: &Path, args: &[String]) -> Result<(), String> {
    let reference = match args {
        [] => false,
        [a] if a == "--reference" => true,
        _ => return Err("usage: cargo xtask waste-counts [--reference]".into()),
    };
    let cc = std::env::var("CC").unwrap_or_else(|_| "cc".into());
    let limits = parse_limits(&std::fs::read_to_string(root.join(LIMITS)).map_err(|e| format!("{LIMITS}: {e}"))?).map_err(|b| b.join("\n"))?;
    let (c, skip) = count(&build(root, &cc, false)?)?;
    let refc = if reference { Some(count(&build(root, &cc, true)?)?) } else { None };
    println!("row\tkind\tlibniji T=0\tlibniji T=4000\tslope or count\tlimit\treference");
    let limit_of = |kind: &str, want: &str| {
        limits.iter().find_map(|l| match l {
            Limit::Tail { row, limit, .. } if kind == "tail" && row == want => Some(limit.to_string()),
            Limit::Lock { row, limit } if kind == "lock" && row == want => Some(limit.to_string()),
            _ => None,
        }).unwrap_or_else(|| "-".into())
    };
    for (row, (a, b)) in &c.tail {
        let r = refc.as_ref().and_then(|(rc, _)| rc.tail.get(row)).map_or("-".into(), |(x, y)| format!("{:.1}", y - x));
        println!("{row}\ttail\t{a:.1}\t{b:.1}\t{:.1}\t{}\t{r}", b - a, limit_of("tail", row));
    }
    for (row, v) in &c.lock {
        let r = refc.as_ref().and_then(|(rc, s)| if s.is_some() { None } else { rc.lock.get(row) }).map_or("-".into(), |v| format!("{v:.2}"));
        println!("{row}\tlock\t-\t-\t{v:.2}\t{}\t{r}", limit_of("lock", row));
    }
    println!("calibration: {}", c.calib.map_or("-".into(), |v| format!("{v:.2}")));
    let (red, notes, ok) = judge(&c, &limits, skip.as_deref());
    for n in notes {
        println!("note: {n}");
    }
    if red.is_empty() {
        println!("waste-counts: {ok}");
        Ok(())
    } else {
        Err(red.join("\n"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn site(file: &str, func: &str, reader: &'static str) -> Site {
        Site { file: file.into(), line: 1, func: func.into(), export: None, reader }
    }

    #[test]
    fn the_scan_finds_reader_calls_with_their_function_and_export() {
        // no spec clause: tooling (PRECHECK-WASTE-CHECKS): the calls are attributed to the innermost fn, the export to
        // the innermost `extern "C" fn`; definitions, comments, strings and bounded readers are not calls.
        let src = "export! { \"GLIBC_2.2.5\";\npub extern \"C\" fn strspn(s: *const c_char) -> size_t {\n    let t = unsafe { strz::strz(s) };\n    // strz(s) in a comment\n    let u = \"strz(s)\";\n    let h = strz::strz_n(s, 4);\n    fn inner(p: *const i32) { let _ = wcsz(p); }\n    let n = unsafe { crate::strz::len(s) };\n    0\n}}\nfn helper(p: *mut i8) -> usize {\n    let a = strz_mut_or_empty(p);\n    let b = strz_opt(p as _);\n    a.len()\n}\nfn strz(p: *const i8) {}\n";
        let got: Vec<(usize, String, Option<String>, &str)> = scan("x.rs", src).into_iter().map(|s| (s.line, s.func, s.export, s.reader)).collect();
        assert_eq!(got, vec![
            (3, "strspn".into(), Some("strspn".into()), "strz"),
            (7, "inner".into(), Some("strspn".into()), "wcsz"),
            (8, "strspn".into(), Some("strspn".into()), "strz::len"),
            (12, "helper".into(), None, "strz_mut"),
            (13, "helper".into(), None, "strz_opt"),
        ]);
    }

    #[test]
    fn selftest_and_test_code_is_exempt_but_not_its_negation() {
        // no spec clause: tooling (PRECHECK-WASTE-CHECKS): the brief exempts self-test-only uses; `not(selftest)` is
        // production code, and the block of `if cfg!(feature = "selftest")` ends at its closing brace.
        let src = "fn a(p: *const i8) {\n    if cfg!(feature = \"selftest\") {\n        let _ = strz(p);\n    }\n    let _ = strz(p);\n}\n#[cfg(feature = \"selftest\")]\nfn b(p: *const i8) {\n    let _ = strz(p);\n}\n#[cfg(not(feature = \"selftest\"))]\nfn c(p: *const i8) {\n    let _ = strz(p);\n}\n#[cfg(test)]\nmod tests {\n    fn d(p: *const i8) { let _ = strz(p); }\n}\n#[cfg(all(feature = \"selftest\", not(niji_portable_scan)))]\nlet _ = wcsz(q);\nfn e(p: *const i8) { let _ = strz(p); }\n";
        let got: Vec<(usize, String)> = scan("x.rs", src).into_iter().map(|s| (s.line, s.func)).collect();
        assert_eq!(got, vec![(5, "a".into()), (13, "c".into()), (21, "e".into())]);
    }

    #[test]
    fn the_definitions_module_is_not_scanned() {
        // no spec clause: tooling (PRECHECK-WASTE-CHECKS): strz.rs composes the readers; those are not uses.
        assert!(scan(DEFINES, "pub fn strz_opt(p: *const i8) { strz(p) }\n").is_empty());
    }

    #[test]
    fn sites_match_as_a_multiset_and_name_new_and_stale_lines() {
        // no spec clause: tooling (PRECHECK-WASTE-CHECKS): a second call in a listed function needs a second line;
        // a line with no call left is stale.
        let sites = vec![site("f.rs", "a", "strz"), site("f.rs", "a", "strz"), site("f.rs", "b", "wcsz")];
        let reasons = parse_sites("# c\nf.rs\ta\tstrz\tstrdup: copies the whole string\nf.rs\tc\tstrz\tINSTANCE: PERF-SPAN-CURSOR\n").unwrap();
        let (new, stale) = match_sites(&sites, &reasons);
        assert_eq!(new.iter().map(|s| (s.func.as_str(), s.reader)).collect::<Vec<_>>(), vec![("a", "strz"), ("b", "wcsz")]);
        assert_eq!(stale.iter().map(|r| r.func.as_str()).collect::<Vec<_>>(), vec!["c"]);
    }

    #[test]
    fn a_reason_line_needs_a_reason_and_a_known_reader() {
        // no spec clause: tooling (PRECHECK-WASTE-CHECKS): the reason format the red names.
        for bad in ["f.rs\ta\tstrz\t-\n", "f.rs\ta\tstrz\n", "f.rs\ta\tstrlen\tcopies the whole string\n", "f.rs\ta\tstrz\tINSTANCE: lower-case\n"] {
            assert!(parse_sites(bad).is_err(), "{bad:?} accepted");
        }
        assert!(parse_sites("f.rs\ta\tstrz::len\tSEED: in place before measure-sites\n").is_ok());
    }

    #[test]
    fn every_parsing_export_needs_a_row_or_a_reason() {
        // no spec clause: tooling (PRECHECK-WASTE-CHECKS): a new export holding a reader call without a tail row or
        // a `norow` line fails; a `norow` line for an export with a row or no call is stale.
        let mut s = site("f.rs", "x", "strz");
        s.export = Some("newparse".into());
        let mut t = site("f.rs", "y", "strz");
        t.export = Some("strtoul".into());
        let limits = parse_limits("tail\tstrtoul\t320\tstrtoul,strtoull\nnorow\tgone\tSEED: no tail row yet\nlock\trand\t1\n").unwrap();
        let (missing, stale) = row_coverage(&[s, t], &limits);
        assert_eq!(missing.into_iter().collect::<Vec<_>>(), vec!["newparse".to_string()]);
        assert_eq!(stale.into_iter().collect::<Vec<_>>(), vec!["gone".to_string()]);
    }

    #[test]
    fn a_row_that_grows_is_red_and_one_within_the_slack_is_not() {
        // no spec clause: tooling (PRECHECK-WASTE-CHECKS): the slope limit, its slack, the locked limit, and rows
        // missing on either side.
        let limits = parse_limits("tail\tflat\t0\t-\ntail\tslope\t1000\t-\ntail\tgone\t0\t-\nlock\tmalloc_free_64\t0\n").unwrap();
        let mut c = Counts::default();
        parse_counts("tail\tflat\t0\t140.0\ntail\tflat\t4000\t156.0\ntail\tslope\t0\t100\ntail\tslope\t4000\t1126.0\ntail\textra\t0\t1\ntail\textra\t4000\t1\ncalib\t1.00\nlock\tmalloc_free_64\t0.00\n", &mut c).unwrap();
        let (red, _, _) = judge(&c, &limits, None);
        assert_eq!(red.len(), 2, "{red:#?}");
        assert!(red[0].contains("`gone`") && red[1].contains("`extra`"), "{red:#?}");
        c.tail.insert("flat".into(), (140.0, 157.0));
        c.lock.insert("malloc_free_64".into(), 1.0);
        let (red, _, _) = judge(&c, &limits, None);
        assert!(red.iter().any(|r| r.contains("`flat`")) && red.iter().any(|r| r.contains("malloc_free_64")), "{red:#?}");
        let (red, notes, _) = judge(&c, &limits, Some("no locked-op counter: x"));
        assert!(!red.iter().any(|r| r.contains("malloc_free_64")) && notes.len() == 1, "{red:#?}");
    }

    #[test]
    fn the_counter_is_trusted_only_when_one_locked_add_reads_one() {
        // no spec clause: tooling (PRECHECK-WASTE-CHECKS): calibration 1.00 +- 0.05, and the event by vendor.
        assert_eq!(calib_problem(Some(1.04)), None);
        assert!(calib_problem(Some(0.91)).is_some_and(|w| w.starts_with("no locked-op counter")));
        assert!(calib_problem(None).is_some());
        assert_eq!(lock_event("vendor_id\t: AuthenticAMD\n").unwrap().0, 0x0c25);
        assert_eq!(lock_event("vendor_id\t: GenuineIntel\n").unwrap().0, 0x21d0);
        assert!(lock_event("vendor_id\t: Other\n").is_err());
    }
}

#[cfg(test)]
mod literal_tests {
    //! no spec clause: the waste lint's literal pattern on synthetic lines.
    use super::{call_text, literal_ctor, runtime_lit, wrapper_call, wrappers};

    #[test]
    fn a_literal_handed_to_a_run_time_constructor_is_found() {
        assert!(literal_ctor("    let p = KStr::from_nul_terminated(b\"/proc/loadavg\\0\")?;").is_some());
        assert!(literal_ctor("x(niji_kernel::KStr::from_nul_free_terminated(b\"a\\0\").unwrap())").is_some());
        assert!(literal_ctor("let b = KPathBuf::new(b\"/dev/zero\").unwrap();").is_some());
        assert!(literal_ctor("let b = KStrBuf::<16>::new(b\"abc\").unwrap();").is_some());
        assert!(literal_ctor("let b = KStrBuf::new(b\"abc\").unwrap();").is_some());
        assert!(literal_ctor("let p = KStr::from_nul_terminated(&b\"/a\\0\"[..])?;").is_some());
        assert!(literal_ctor("let p = KStr::from_nul_terminated(br\"/a\\0\")?;").is_some());
        // A call wrapped after its `(`.
        assert!(literal_ctor(&call_text("let p = KStr::from_nul_terminated(", Some("    b\"/a\\0\")?;"))).is_some());
        assert!(literal_ctor(&call_text("let p = KStr::from_nul_terminated(", Some("    PATH_LOG,"))).is_some());
    }

    #[test]
    fn a_constant_handed_to_a_run_time_constructor_is_found() {
        assert!(literal_ctor("socket: KStr::from_nul_terminated(PATH_LOG)?,").is_some());
        assert!(literal_ctor("open(KStr::from_nul_terminated(acct::UTMP)?, 0)").is_some());
        assert!(literal_ctor("let b = KPathBuf::new(NAME_2)?;").is_some());
    }

    #[test]
    fn a_built_literal_a_variable_or_a_comment_passes() {
        assert!(literal_ctor("let p = niji_kernel::kpath!(\"/proc/loadavg\");").is_none());
        assert!(literal_ctor("let p = KStr::from_nul_terminated(&buf[..=n])?;").is_none());
        assert!(literal_ctor("let b = KStrBuf::<16>::new(name)?;").is_none());
        assert!(literal_ctor("let p = KStr::from_nul_terminated(file)?;").is_none());
        assert!(literal_ctor("let p = KStr::from_nul_terminated(N)?;").is_none());
        assert!(literal_ctor("let p = KStr::from_nul_terminated(Path::get(x))?;").is_none());
        assert!(literal_ctor("    // KStr::from_nul_terminated(b\"x\\0\") was the old way").is_none());
    }

    #[test]
    fn a_run_time_lit_call_is_found_and_a_const_one_passes() {
        assert!(runtime_lit("let p = KStr::lit(bytes);"));
        assert!(!runtime_lit("const { $crate::KStr::lit(::core::concat!($s, \"\\0\").as_bytes()) }"));
        assert!(!runtime_lit("let p = const { KStr::lit(b\"/a\\0\") };"));
        assert!(!runtime_lit("    // KStr::lit(b) in a comment"));
        assert!(!runtime_lit("const X: KStr<'static> = KStr::lit(b\"/a\\0\");"));
        assert!(!runtime_lit("pub static Y: KStr<'static> = KStr::lit(b\"/a\\0\");"));
    }

    #[test]
    fn a_private_wrapper_and_its_literal_calls_are_found() {
        let src = [
            "fn kstr(b: &'static [u8]) -> KStr<'static> {",
            "    match KStr::from_nul_terminated(b) {",
            "        Ok(k) => k,",
            "        Err(e) => fatal(e),",
            "    }",
            "}",
            "fn view(z: &[u8]) -> Result<KStr<'_>> {",
            "    KStr::from_nul_terminated(z)",
            "}",
            "fn other(z: &[u8]) -> usize {",
            "    z.len()",
            "}",
        ];
        let ws = wrappers(&src);
        let names: Vec<(&str, bool)> = ws.iter().map(|w| (w.name.as_str(), w.takes_static)).collect();
        assert_eq!(names, [("kstr", true), ("view", false)]);
        assert_eq!(wrapper_call("    raw::execve(kstr(b\"/bin/sh\\0\"), a, e)", &ws), Some("kstr"));
        assert_eq!(wrapper_call("let p = view(SH)?;", &ws), Some("view"));
        assert_eq!(wrapper_call(&call_text("open(view(", Some("    b\"..\\0\")?)")), &ws), Some("view"));
        assert_eq!(wrapper_call("let p = view(&name)?;", &ws), None);
        assert_eq!(wrapper_call("let p = kpath!(\".\");", &ws), None);
        assert_eq!(wrapper_call("let p = preview(b\"x\\0\");", &ws), None);
    }
}
