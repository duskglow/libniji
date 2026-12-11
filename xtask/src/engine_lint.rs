//! One engine per grammar (EFFICIENT-BY-CONSTRUCTION pillar 2, docs/plans/EFFICIENT-BY-CONSTRUCTION-DESIGN-ANALYSIS.md
//! section 4): the two rules of the waste lint family that keep a second engine out, run in the `purity` step of
//! `cargo xtask static` and precheck. Their rows live in the family's one allow-list, [`waste::SITES`], as
//! `file<TAB>function<TAB>kind<TAB>reason` lines, matched as a multiset on file, function and kind:
//!
//! 1. `text-loop`: a function of `crates/boundary/src` (outside the readers' module, `strz.rs`) that receives C text (a
//!    parameter whose type is a raw pointer to `c_char`, `i8` or `wchar_t`, at any depth) holds no `loop`, `while` or
//!    `for`. The boundary converts and calls; walking text is the engine's (core) or a reader's (strz.rs). Any loop
//!    in such a function counts, whatever it walks: the check cannot tell what a loop reads, so a loop over an array
//!    of texts needs its row too.
//! 2. `tier-name`: a function named `*_short`, `*_fast`, `*_quick`, `*_simple` or `*_lone` in `crates/*/src` is a
//!    second tier beside an engine: a fast path belongs inside the engine or the source's bulk hook.
//!
//! Code built only into the unit tests or the self-test build is exempt, as in the waste lint ([`waste::production`]).
//! A row's reason starts with one of [`REASONS`]: `two-phase-design` only for a tier of libm (`crates/math/`, whose
//! fast and accurate phases are its design, LIBM-DESIGN-ANALYSIS); `LOCAL(<reason>)` for a documented local fix (the
//! same mark at the site, the why in the handoff); `Legacy` only for the baseline taken when the rules landed, whose
//! count per kind may only fall ([`LEGACY_ROWS`]: lowered with the rows it counts).
//!
//! Not caught: a grammar copied inside `core` under a name without a tier suffix (review and the duplication signal of
//! `cargo xtask health` catch that), and a loop in a boundary function that takes its text as a slice or a reader's
//! result rather than a C pointer.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::waste;

pub(crate) const TEXT_LOOP: &str = waste::ENGINE_KINDS[0];
pub(crate) const TIER_NAME: &str = waste::ENGINE_KINDS[1];
/// The row kinds of these rules in [`waste::SITES`].
pub(crate) const KINDS: &[&str] = waste::ENGINE_KINDS;
/// The boundary's sources and the module that defines its readers.
const BOUNDARY: &str = "crates/boundary/src";
const READERS: &str = "crates/boundary/src/strz.rs";
/// The tier suffixes of a function name.
const TIERS: &[&str] = &["_short", "_fast", "_quick", "_simple", "_lone"];
/// The units a pointer to C text points at.
const TEXT_UNITS: &[&str] = &["c_char", "i8", "wchar_t"];
/// libm, where `two-phase-design` tiers may live.
const LIBM: &str = "crates/math/";
/// The reason words a row may start with.
const REASONS: &[&str] = &["Legacy", "two-phase-design", "LOCAL("];
/// The baseline's `Legacy` rows per kind: the count may only fall; a branch that removes rows lowers its number.
const LEGACY_ROWS: &[(&str, usize)] = &[(TEXT_LOOP, 2), (TIER_NAME, 38)];

/// One function definition with a body, in masked text.
#[derive(Debug)]
struct Def {
    name: String,
    line: usize,
    /// The text from the name to the body's opening brace.
    sig: String,
    /// The body's braces (open, close).
    body: (usize, usize),
}

/// A function the rules need a row for.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Hit {
    pub file: String,
    pub line: usize,
    pub func: String,
    pub kind: &'static str,
}

fn ident(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// Whether the word `w` stands at `i` of `m` on identifier boundaries.
fn word_at(m: &[char], i: usize, w: &str) -> bool {
    let n = w.chars().count();
    i + n <= m.len() && m[i..i + n].iter().copied().eq(w.chars()) && (i == 0 || !ident(m[i - 1])) && m.get(i + n).is_none_or(|c| !ident(*c))
}

/// The brace closing the one opened at `open` (masked text: no brace in a comment or literal).
fn close_of(m: &[char], open: usize) -> Option<usize> {
    let mut depth = 0i64;
    for (k, c) in m.iter().enumerate().skip(open) {
        match c {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(k);
                }
            }
            _ => {}
        }
    }
    None
}

/// Every `fn` with a body in masked text `m`, nested ones too. A declaration without a body (`;`) and a macro's
/// `fn $name` are skipped.
fn defs(m: &[char]) -> Vec<Def> {
    let mut out = Vec::new();
    let mut line = 1;
    let mut i = 0;
    while i < m.len() {
        if m[i] == '\n' {
            line += 1;
        }
        if !word_at(m, i, "fn") {
            i += 1;
            continue;
        }
        let mut j = i + 2;
        while j < m.len() && m[j].is_whitespace() {
            j += 1;
        }
        let start = j;
        while j < m.len() && ident(m[j]) {
            j += 1;
        }
        if j == start {
            i += 2;
            continue;
        }
        let name: String = m[start..j].iter().collect();
        // The signature ends at the first `{` or `;` outside parentheses and brackets.
        let mut depth = 0i64;
        let mut k = j;
        while k < m.len() {
            match m[k] {
                '(' | '[' => depth += 1,
                ')' | ']' => depth -= 1,
                '{' | ';' if depth == 0 => break,
                _ => {}
            }
            k += 1;
        }
        if m.get(k) == Some(&'{')
            && let Some(close) = close_of(m, k)
        {
            out.push(Def { name, line, sig: m[j..k].iter().collect(), body: (k, close) });
        }
        i = j;
    }
    out
}

/// Whether a signature takes C text: a raw pointer (at any depth) to one of [`TEXT_UNITS`], by any path.
fn takes_text(sig: &str) -> bool {
    let toks: Vec<&str> = sig.split(|c: char| !(ident(c) || c == '*' || c == ':')).filter(|t| !t.is_empty()).collect();
    toks.windows(2).any(|w| (w[0] == "*const" || w[0] == "*mut") && TEXT_UNITS.contains(&w[1].rsplit("::").next().unwrap_or("")))
}

/// The first loop keyword in `m[from..to]` outside the spans `skip` (nested functions), as (position): `loop`,
/// `while`, and `for` that starts a loop (not `for<'a>` nor the `for` of an `impl ... for`).
fn first_loop(m: &[char], from: usize, to: usize, skip: &[(usize, usize)]) -> Option<usize> {
    let mut k = from;
    while k < to {
        if let Some(&(_, e)) = skip.iter().find(|(a, e)| *a <= k && k <= *e) {
            k = e + 1;
            continue;
        }
        if word_at(m, k, "loop") || word_at(m, k, "while") {
            return Some(k);
        }
        if word_at(m, k, "for") {
            let mut j = k + 3;
            while j < to && m[j].is_whitespace() {
                j += 1;
            }
            let stmt_start = m[from..k].iter().rposition(|c| matches!(c, ';' | '{' | '}')).map_or(from, |p| from + p);
            let in_impl = (stmt_start..k).any(|p| word_at(m, p, "impl"));
            if m.get(j) != Some(&'<') && !in_impl {
                return Some(k);
            }
        }
        k += 1;
    }
    None
}

/// The functions of one source file (`rel` from the workspace root) that need a row.
pub(crate) fn scan(rel: &str, text: &str) -> Vec<Hit> {
    let m = waste::production(text);
    let all = defs(&m);
    let mut out = Vec::new();
    let boundary = rel.starts_with(BOUNDARY) && rel != READERS;
    for d in &all {
        if TIERS.iter().any(|t| d.name.ends_with(t)) {
            out.push(Hit { file: rel.into(), line: d.line, func: d.name.clone(), kind: TIER_NAME });
        }
        if boundary && takes_text(&d.sig) {
            let nested: Vec<(usize, usize)> = all.iter().filter(|n| n.body.0 > d.body.0 && n.body.1 < d.body.1).map(|n| n.body).collect();
            if let Some(at) = first_loop(&m, d.body.0 + 1, d.body.1, &nested) {
                let line = 1 + m[..at].iter().filter(|c| **c == '\n').count();
                out.push(Hit { file: rel.into(), line, func: d.name.clone(), kind: TEXT_LOOP });
            }
        }
    }
    out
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

/// Every hit of the tree: the sources of each `crates/<crate>/src`, in path order.
pub(crate) fn tree_hits(root: &Path) -> Result<Vec<Hit>, String> {
    let mut files = Vec::new();
    for c in std::fs::read_dir(root.join("crates")).map_err(|e| format!("crates: {e}"))? {
        let src = c.map_err(|e| e.to_string())?.path().join("src");
        if src.is_dir() {
            collect_rs(&src, &mut files)?;
        }
    }
    files.sort();
    let mut out = Vec::new();
    for f in files {
        let rel = f.strip_prefix(root).map_err(|e| e.to_string())?.to_string_lossy().into_owned();
        let text = std::fs::read_to_string(&f).map_err(|e| format!("{rel}: {e}"))?;
        out.extend(scan(&rel, &text));
    }
    Ok(out)
}

/// What is wrong with a row's reason (`None`: nothing).
fn reason_problem(r: &waste::Reason) -> Option<String> {
    let Some(word) = REASONS.iter().find(|w| r.reason.starts_with(**w)) else {
        return Some(format!("a `{}` reason starts with one of {}", r.reader, REASONS.join(", ")));
    };
    if *word == "two-phase-design" && !(r.reader == TIER_NAME && r.file.starts_with(LIBM)) {
        return Some(format!("`two-phase-design` is a reason only for a libm tier ({LIBM}, kind {TIER_NAME})"));
    }
    if *word == "LOCAL(" && !r.reason.contains(')') {
        return Some("`LOCAL(<reason>)` names its reason in the parentheses".into());
    }
    None
}

/// The errors of the hits against the rows of [`KINDS`].
pub(crate) fn errors(hits: &[Hit], rows: &[waste::Reason]) -> Vec<String> {
    let sites = waste::SITES;
    let mut out = Vec::new();
    let rows: Vec<&waste::Reason> = rows.iter().filter(|r| KINDS.contains(&r.reader.as_str())).collect();
    for r in &rows {
        if let Some(p) = reason_problem(r) {
            out.push(format!("{sites}: `{}\t{}\t{}`: {p}", r.file, r.func, r.reader));
        }
    }
    let mut want: BTreeMap<(&str, &str, &str), Vec<&Hit>> = BTreeMap::new();
    for h in hits {
        want.entry((h.file.as_str(), h.func.as_str(), h.kind)).or_default().push(h);
    }
    let mut have: BTreeMap<(&str, &str, &str), usize> = BTreeMap::new();
    for r in &rows {
        *have.entry((r.file.as_str(), r.func.as_str(), r.reader.as_str())).or_default() += 1;
    }
    for (k, hs) in &want {
        let n = have.get(k).copied().unwrap_or(0);
        for h in hs.iter().skip(n) {
            out.push(match h.kind {
                TEXT_LOOP => format!("{}:{}: `{}` receives C text and loops: the boundary converts and calls; walk the text in the engine (core) or a reader (strz.rs). A documented local fix marks the site `LOCAL(<reason>)` and adds to {sites}:\n\t{}\t{}\t{TEXT_LOOP}\tLOCAL(<reason>): <why the walk cannot be the engine's>", h.file, h.line, h.func, h.file, h.func),
                _ => format!("{}:{}: `{}` is a tier-named function, a second path beside an engine: put the fast path inside the engine or the source's bulk hook. A documented local fix marks the site `LOCAL(<reason>)` and adds to {sites}:\n\t{}\t{}\t{TIER_NAME}\tLOCAL(<reason>): <why>", h.file, h.line, h.func, h.file, h.func),
            });
        }
    }
    for (k, n) in &have {
        let found = want.get(k).map_or(0, Vec::len);
        if *n > found {
            out.push(format!("{sites}: `{}\t{}\t{}`: {} line(s) name no {} in the tree: remove them", k.0, k.1, k.2, n - found, if k.2 == TEXT_LOOP { "loop over C text" } else { "tier-named function" }));
        }
    }
    for (kind, ceiling) in LEGACY_ROWS {
        let n = rows.iter().filter(|r| r.reader == *kind && r.reason.starts_with("Legacy")).count();
        if n > *ceiling {
            out.push(format!("{sites}: {n} `Legacy` {kind} rows, more than the baseline's {ceiling}: `Legacy` is only for the baseline; fix the site or give it a `LOCAL(<reason>)` row"));
        } else if n < *ceiling {
            out.push(format!("{sites}: {n} `Legacy` {kind} rows, fewer than {ceiling}: lower `LEGACY_ROWS` in xtask/src/engine_lint.rs to {n} (the count may only fall)"));
        }
    }
    out
}

/// The rules over the tree, for `purity`.
pub(crate) fn check(root: &Path) -> Result<Vec<String>, String> {
    let rows = waste::parse_sites(&std::fs::read_to_string(root.join(waste::SITES)).map_err(|e| format!("{}: {e}", waste::SITES))?).map_err(|bad| bad.join("\n"))?;
    Ok(errors(&tree_hits(root)?, &rows))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SRC: &str = r#"
fn helper(p: *const c_char) -> usize {
    let mut n = 0;
    while unsafe { *p.add(n) } != 0 { n += 1; }
    n
}
fn hrtb(p: *const core::ffi::c_char) { let _f: Option<&dyn for<'a> Fn(&'a u8)> = None; let _ = p; }
fn nested(p: *mut *mut wchar_t) {
    fn inner(v: &[u8]) { for _ in v {} }
    inner(b"x");
}
fn no_text(v: &[u8]) { for _ in v {} }
fn comment_only(p: *const i8) { /* loop while for */ let _ = "for loop"; }
fn parse_head_short(s: &[u8]) {}
#[cfg(test)]
fn test_only_fast(p: *const i8) { loop {} }
"#;

    #[test]
    fn the_scan_finds_text_loops_and_tier_names() {
        let hits = scan("crates/boundary/src/x.rs", SRC);
        let got: Vec<(&str, &str, usize)> = hits.iter().map(|h| (h.func.as_str(), h.kind, h.line)).collect();
        assert_eq!(got, vec![("helper", TEXT_LOOP, 4), ("parse_head_short", TIER_NAME, 14)]);
        // The readers' module and code outside the boundary walk text by design.
        assert!(scan(READERS, SRC).iter().all(|h| h.kind == TIER_NAME));
        assert!(scan("crates/core/src/x.rs", SRC).iter().all(|h| h.kind == TIER_NAME));
    }

    #[test]
    fn a_text_pointer_at_any_depth_and_path_takes_text() {
        for s in ["(p: *const c_char)", "(p: *const *const libc::c_char)", "(w: *mut wchar_t, n: usize)", "(p: *const i8)"] {
            assert!(takes_text(s), "{s}");
        }
        for s in ["(p: *const u8)", "(p: *mut c_void)", "(n: i8)", "(p: &c_char)"] {
            assert!(!takes_text(s), "{s}");
        }
    }

    fn row(file: &str, func: &str, kind: &str, reason: &str) -> waste::Reason {
        waste::Reason { file: file.into(), func: func.into(), reader: kind.into(), reason: reason.into() }
    }

    #[test]
    fn rows_match_hits_and_reasons_come_from_the_vocabulary() {
        let hits = scan("crates/boundary/src/x.rs", SRC);
        // No rows: both hits are red (the Legacy counts are red too, as the baseline differs).
        let e = errors(&hits, &[]);
        assert_eq!(e.iter().filter(|l| l.contains("receives C text and loops")).count(), 1, "{e:?}");
        assert_eq!(e.iter().filter(|l| l.contains("tier-named function")).count(), 1, "{e:?}");
        let ok = [row("crates/boundary/src/x.rs", "helper", TEXT_LOOP, "LOCAL(no engine): one byte"), row("crates/boundary/src/x.rs", "parse_head_short", TIER_NAME, "LOCAL(probe): a test")];
        let e = errors(&hits, &ok);
        assert!(e.iter().all(|l| l.contains("LEGACY_ROWS")), "{e:?}");
        // A stale row, a reason outside the vocabulary and two-phase-design outside libm are red.
        let bad = [row("crates/boundary/src/x.rs", "gone", TEXT_LOOP, "LOCAL(x): y"), row("crates/boundary/src/x.rs", "helper", TEXT_LOOP, "because"), row("crates/boundary/src/x.rs", "parse_head_short", TIER_NAME, "two-phase-design: no")];
        let e = errors(&hits, &bad);
        assert!(e.iter().any(|l| l.contains("gone") && l.contains("remove them")), "{e:?}");
        assert!(e.iter().any(|l| l.contains("starts with one of")), "{e:?}");
        assert!(e.iter().any(|l| l.contains("only for a libm tier")), "{e:?}");
        assert!(reason_problem(&row("crates/math/src/a.rs", "f_fast", TIER_NAME, "two-phase-design: the quick phase")).is_none());
    }

    #[test]
    fn legacy_rows_may_only_fall() {
        let ceiling = LEGACY_ROWS.iter().find(|(k, _)| *k == TIER_NAME).map(|(_, n)| *n).unwrap_or(0);
        let rows: Vec<waste::Reason> = (0..=ceiling).map(|i| row("crates/core/src/a.rs", &format!("f{i}_fast"), TIER_NAME, "Legacy: baseline")).collect();
        let hits: Vec<Hit> = rows.iter().map(|r| Hit { file: r.file.clone(), line: 1, func: r.func.clone(), kind: TIER_NAME }).collect();
        let e = errors(&hits, &rows);
        assert!(e.iter().any(|l| l.contains("more than the baseline")), "{e:?}");
        let e = errors(&hits[1..], &rows[1..]);
        assert!(!e.iter().any(|l| l.contains(&format!("Legacy` {TIER_NAME}"))), "{e:?}");
    }
}
