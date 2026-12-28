//! The waste checks: three performance-waste patterns that static and counted checks detect before
//! review. The instruction counts of `cargo xtask bench` cannot see them: their inputs are short,
//! and one locked operation is one instruction.
//!
//! 1. `measure-sites` (static check, pattern a, a whole-input measure): every call of an unbounded reader in
//!    `crates/boundary/src` ([`READERS`]: `strz`, `strz_opt`, `strz_mut*`, `wcsz*`, `ZText::whole`, `strz::len`, `CText::text_at`)
//!    has a line in [`SITES`]: `file<TAB>function<TAB>reader<TAB>reason`, one line per call (lines are matched as a
//!    multiset on file, enclosing function and reader, so a moved line keeps its entry and a second call in the same
//!    function needs a second line). The reason says why the function needs the whole input ("strdup: copies the
//!    whole string"); a known instance reads `INSTANCE: <brief id>` until its fixing brief removes the measure; the
//!    lines in place before this check read `SEED: ...` (no reason written yet). A call with no line, or a line with
//!    no call left, is red. Exempt: `strz.rs` (it defines the readers) and code that builds only into the unit tests
//!    or the self-test build: the item (statement, field, arm) under a plain `#[cfg(P)]`, and the arm of
//!    `if cfg!(P) {` up to its closing brace (its `else` is production code), where P is `test`,
//!    `feature = "selftest"`, an `all(..)` holding one of them or an `any(..)` of only them; never `cfg_attr` (it keeps
//!    the item), `not(..)` or a condition with more than the `cfg!`. The scan reads the file masked: comments and
//!    literal contents (multi-line and raw strings too) are blanked in place, so no brace in them counts.
//!    The same check keeps the tail rows complete: every export (`extern "C" fn`) holding a reader call is named by a
//!    `tail` row of [`LIMITS`] or by a `norow` line with its reason, so a new parsing export without a row fails.
//! 2. `waste-counts` tail rows (precheck; patterns a, b and f): [`PROGRAM`] linked against `target/niji/libc.a`
//!    counts user-mode instructions per call with a tail of T = 0 and T = 4000 units after the head the result
//!    needs; T = 4000 minus T = 0 (the slope) must not exceed the row's limit in [`LIMITS`] by more than
//!    [`TAIL_SLACK_ABS`] + [`TAIL_SLACK_REL`] of it. A row the program also counts at T = 1 is judged from T = 1
//!    (flatness in the tail; T = 1 minus T = 0 is the head read, reported only), and its T = 0 count has a `t0`
//!    bound ([`HEAD_SLACK_ABS`] + [`HEAD_SLACK_REL`]), judged only on release products. Limits
//!    start at the measured baseline and are lowered by fixing stories (to the reference's slope + 2,
//!    `cargo xtask waste-counts --reference`).
//!    The run rows of the same program count a parse whose result needs every unit of a long run (digits, white
//!    space) at T = [`RUN_SHORT`] and T = [`RUN_LONG`] units: the instructions per unit between the two must not
//!    exceed the row's `run` limit by more than [`RUN_SLACK_ABS`] + [`RUN_SLACK_REL`] of it, so cost that grows
//!    faster than linear (an engine re-reading what it read) is red whatever engine has it.
//! 3. `waste-counts` locked rows (pattern d): the same program counts a raw locked-operation event per call of the
//!    fixed single-thread rows ([`lock_event`]: AMD event 0x25 unit masks 0x04 and 0x08, Intel MEM_INST_RETIRED /
//!    MEM_UOPS_RETIRED.LOCK_LOADS), after a calibration row of exactly one locked add, which must read
//!    1.00 +- [`CALIB_TOL`]; otherwise this part is skipped with the reason "no locked-op counter" (a NOTE). A row
//!    whose count exceeds its limit by more than [`LOCK_SLACK`] is red.
//!
//! The counted part runs only on this tree's products as they are (`so::products_current`): `target/niji` whose
//! manifest is this tree's (a gate run on this head leaves it so), or a set the product cache holds (a key taken
//! without building; then `cargo xtask so` is a copy, seconds). Precheck never builds products (minutes): without
//! them it is a NOTE naming [`NOT_COUNTED`]'s command. A pass is stored under a key over everything the counts depend on
//! ([`counts_key`]: the products, the program, the limits, the checker, the compiler and the CPU), so precheck
//! counts again only when one of them changed; `NIJI_WASTE_CACHE=0` always counts, the CI train (`NIJI_TRAIN`) too.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;

/// The reason list of the measure sites.
pub(crate) const SITES: &str = "bench/waste/measure-sites.tsv";
/// The row kinds of the one-engine rules (engine_lint.rs, run by `purity`): rows of [`SITES`], not reader calls.
pub(crate) const ENGINE_KINDS: &[&str] = &["text-loop", "tier-name"];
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
    ("whole", "wcsz"),
    ("text_at", "text_at"),
];
/// A tail row may grow by this many instructions per call plus [`TAIL_SLACK_REL`] of its limit.
pub(crate) const TAIL_SLACK_ABS: f64 = 16.0;
pub(crate) const TAIL_SLACK_REL: f64 = 0.01;
/// The run lengths the run rows are counted at.
pub(crate) const RUN_SHORT: f64 = 4000.0;
pub(crate) const RUN_LONG: f64 = 100000.0;
/// A run row may cost this many instructions per unit plus [`RUN_SLACK_REL`] of its limit above its limit.
pub(crate) const RUN_SLACK_ABS: f64 = 0.5;
pub(crate) const RUN_SLACK_REL: f64 = 0.02;
/// A `t0` row may count this many instructions per call plus [`HEAD_SLACK_REL`] of its bound above its bound.
pub(crate) const HEAD_SLACK_ABS: f64 = 2.0;
pub(crate) const HEAD_SLACK_REL: f64 = 0.01;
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

/// Whether `c` can be part of an identifier.
fn ident_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// `src` with comments (nested block comments too) and the contents of string, raw string, byte and character
/// literals replaced by spaces; a literal's delimiters stay, and every newline stays where it was, so lines and
/// columns of the result are those of `src`, and a literal or comment that spans lines cannot throw the brace depth off.
pub(crate) fn mask(src: &str) -> Vec<char> {
    let b: Vec<char> = src.chars().collect();
    let mut o = b.clone();
    let blank = |o: &mut Vec<char>, from: usize, to: usize| {
        for c in &mut o[from..to.min(b.len())] {
            if *c != '\n' {
                *c = ' ';
            }
        }
    };
    let mut i = 0;
    while i < b.len() {
        let at = |k: usize| b.get(k).copied();
        let prev_ident = i > 0 && ident_char(b[i - 1]);
        match b[i] {
            '/' if at(i + 1) == Some('/') => {
                let end = b[i..].iter().position(|&c| c == '\n').map_or(b.len(), |p| i + p);
                blank(&mut o, i, end);
                i = end;
            }
            '/' if at(i + 1) == Some('*') => {
                let (mut j, mut nest) = (i + 2, 1);
                while j < b.len() && nest > 0 {
                    if b[j] == '/' && at(j + 1) == Some('*') {
                        nest += 1;
                        j += 2;
                    } else if b[j] == '*' && at(j + 1) == Some('/') {
                        nest -= 1;
                        j += 2;
                    } else {
                        j += 1;
                    }
                }
                blank(&mut o, i, j);
                i = j;
            }
            // A raw string: `r"..."`, `r#"..."#`, `br#"..."#` (not the `r` ending an identifier).
            'r' if !prev_ident || (b[i - 1] == 'b' && (i < 2 || !ident_char(b[i - 2]))) => {
                let hashes = b[i + 1..].iter().take_while(|&&c| c == '#').count();
                if at(i + 1 + hashes) != Some('"') {
                    i += 1;
                    continue;
                }
                let open = i + 1 + hashes;
                let mut j = open + 1;
                while j < b.len() && !(b[j] == '"' && b[j + 1..].iter().take(hashes).filter(|&&c| c == '#').count() == hashes) {
                    j += 1;
                }
                blank(&mut o, open + 1, j);
                i = j + 1 + hashes;
            }
            '"' => {
                let mut j = i + 1;
                while j < b.len() && b[j] != '"' {
                    j += if b[j] == '\\' { 2 } else { 1 };
                }
                blank(&mut o, i + 1, j);
                i = j + 1;
            }
            // A character literal (`'x'`, `'\n'`, `'\u{1F}'`, `'\''`); a lifetime or label (`'a`) is kept.
            '\'' if at(i + 1) == Some('\\') => {
                let mut j = i + 3;
                while j < b.len() && b[j] != '\'' && b[j] != '\n' {
                    j += 1;
                }
                blank(&mut o, i + 1, j);
                i = j + 1;
            }
            '\'' if at(i + 2) == Some('\'') => {
                blank(&mut o, i + 1, i + 2);
                i += 3;
            }
            _ => i += 1,
        }
    }
    o
}

/// A `cfg` predicate, as far as the exemption needs it.
#[derive(Debug, PartialEq)]
enum Pred {
    Test,
    Selftest,
    All(Vec<Pred>),
    Any(Vec<Pred>),
    /// `not(..)` or any other option: true in some production build.
    Other,
}

impl Pred {
    /// Whether the predicate holds only in the unit tests or the self-test build: `test`, `feature = "selftest"`,
    /// `all(..)` with one such part, `any(..)` whose every part is one. `not(..)` never is.
    fn test_only(&self) -> bool {
        match self {
            Pred::Test | Pred::Selftest => true,
            Pred::All(v) => v.iter().any(Pred::test_only),
            Pred::Any(v) => !v.is_empty() && v.iter().all(Pred::test_only),
            Pred::Other => false,
        }
    }
}

/// Parses the predicate starting at `*i` of `s` (the raw text: option values are read); `None` when it is not one.
fn parse_pred(s: &[char], i: &mut usize) -> Option<Pred> {
    let ws = |i: &mut usize| {
        while *i < s.len() && s[*i].is_whitespace() {
            *i += 1;
        }
    };
    ws(i);
    let start = *i;
    while *i < s.len() && ident_char(s[*i]) {
        *i += 1;
    }
    let name: String = s[start..*i].iter().collect();
    if name.is_empty() {
        return None;
    }
    ws(i);
    match s.get(*i) {
        Some('(') => {
            *i += 1;
            let mut parts = Vec::new();
            loop {
                ws(i);
                if s.get(*i) == Some(&')') {
                    *i += 1;
                    break;
                }
                parts.push(parse_pred(s, i)?);
                ws(i);
                match s.get(*i) {
                    Some(',') => *i += 1,
                    Some(')') => {}
                    _ => return None,
                }
            }
            Some(match name.as_str() {
                "all" => Pred::All(parts),
                "any" => Pred::Any(parts),
                _ => Pred::Other,
            })
        }
        Some('=') => {
            *i += 1;
            ws(i);
            if s.get(*i) != Some(&'"') {
                return None;
            }
            let v0 = *i + 1;
            let end = s[v0..].iter().position(|&c| c == '"')? + v0;
            *i = end + 1;
            let value: String = s[v0..end].iter().collect();
            Some(if name == "feature" && value == "selftest" { Pred::Selftest } else { Pred::Other })
        }
        _ => Some(if name == "test" { Pred::Test } else { Pred::Other }),
    }
}

/// The index of the bracket closing the one opened at `open` in the masked text `m` (`None`: unbalanced).
fn closing(m: &[char], open: usize) -> Option<usize> {
    let mut depth = 0i64;
    for (k, &c) in m.iter().enumerate().skip(open) {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => {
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

/// The test-only predicate of the attribute `#[cfg(..)]` / `#![cfg(..)]` whose `[` is at `open`: its `]`, when the
/// attribute is a plain `cfg` (never `cfg_attr`: that keeps the item) and its predicate holds only in tests.
fn test_only_cfg_attr(raw: &[char], m: &[char], open: usize) -> Option<usize> {
    let close = closing(m, open)?;
    let mut i = open + 1;
    while i < close && m[i].is_whitespace() {
        i += 1;
    }
    let word: String = m[i..close].iter().take_while(|&&c| ident_char(c)).collect();
    if word != "cfg" {
        return None;
    }
    i += 3;
    while i < close && m[i].is_whitespace() {
        i += 1;
    }
    if m.get(i) != Some(&'(') {
        return None;
    }
    let mut j = i + 1;
    let pred = parse_pred(raw, &mut j)?;
    while j < close && m[j].is_whitespace() {
        j += 1;
    }
    (m.get(j) == Some(&')') && pred.test_only()).then_some(close)
}

/// Words that start an item: its span ends at its `;` or at the brace closing its body, never at a comma (which an
/// item's generics or signature may hold).
const ITEM_WORDS: &[&str] = &["fn", "mod", "impl", "struct", "enum", "union", "trait", "use", "const", "static", "type", "macro_rules", "extern", "pub", "unsafe", "async"];

/// The end (exclusive) of the item, statement, field or arm starting at `from` (after its attribute), in `m`: its
/// `;` or (not for an item) `,` at depth 0, or the brace closing its first `{` at depth 0; a `}` closing the
/// enclosing block ends it before that brace.
fn item_end(m: &[char], from: usize) -> usize {
    // The first words after any further attributes and a visibility (`pub`, `pub(crate)`): `pub x: T,` is a field.
    let mut s = from;
    let mut words = Vec::new();
    while s < m.len() && words.len() < 2 {
        if m[s].is_whitespace() {
            s += 1;
        } else if m[s] == '#' && m.get(s + 1) == Some(&'[') {
            s = closing(m, s + 1).map_or(m.len(), |c| c + 1);
        } else if m[s] == '(' && words == ["pub"] {
            s = closing(m, s).map_or(m.len(), |c| c + 1);
        } else {
            let w: String = m[s..].iter().take_while(|&&c| ident_char(c)).collect();
            if w.is_empty() {
                break;
            }
            s += w.chars().count();
            let first = words.is_empty();
            words.push(w);
            if !(first && words[0] == "pub") {
                break;
            }
        }
    }
    let item = words.last().is_some_and(|w| ITEM_WORDS.contains(&w.as_str()) && w != "pub");
    let mut depth = 0i64;
    let mut k = from;
    while k < m.len() {
        match m[k] {
            '(' | '[' => depth += 1,
            ')' | ']' => depth -= 1,
            '{' if depth == 0 => return closing(m, k).map_or(m.len(), |c| c + 1),
            '{' => depth += 1,
            '}' if depth == 0 => return k,
            '}' => depth -= 1,
            ';' if depth == 0 => return k + 1,
            ',' if depth == 0 && !item => return k + 1,
            _ => {}
        }
        k += 1;
    }
    m.len()
}

/// The spans (start, end exclusive) of `src` that build only into the unit tests or the self-test build: an item,
/// statement, field or arm under `#[cfg(P)]`, the rest of the block under `#![cfg(P)]`, and the arm of
/// `if cfg!(P) {` (to its closing brace: an `else` is production code), P test-only ([`Pred::test_only`]).
fn exempt_spans(raw: &[char], m: &[char]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut k = 0;
    while k < m.len() {
        if m[k] == '#' {
            let inner = m.get(k + 1) == Some(&'!');
            let open = k + 1 + usize::from(inner);
            if m.get(open) == Some(&'[')
                && let Some(close) = test_only_cfg_attr(raw, m, open)
            {
                let end = if inner {
                    // To the brace closing the enclosing block (or the end of the file).
                    let mut depth = 0i64;
                    let mut e = close + 1;
                    while e < m.len() {
                        match m[e] {
                            '{' => depth += 1,
                            '}' if depth == 0 => break,
                            '}' => depth -= 1,
                            _ => {}
                        }
                        e += 1;
                    }
                    e
                } else {
                    item_end(m, close + 1)
                };
                out.push((k, end));
                k = end;
                continue;
            }
        }
        if m[k..].starts_with(&['c', 'f', 'g', '!', '(']) && (k == 0 || !ident_char(m[k - 1])) {
            // Only `if cfg!(P) {` (or `else if`): the condition is the predicate alone.
            let mut b = k;
            while b > 0 && m[b - 1].is_whitespace() {
                b -= 1;
            }
            let is_if = b >= 2 && m[b - 2..b] == ['i', 'f'] && (b == 2 || !ident_char(m[b - 3]));
            let pclose = closing(m, k + 4);
            let mut p = k + 5;
            let pred = parse_pred(raw, &mut p);
            while p < m.len() && m[p].is_whitespace() {
                p += 1;
            }
            if is_if
                && let Some(pclose) = pclose
                && p == pclose
                && pred.is_some_and(|q| q.test_only())
            {
                let mut j = pclose + 1;
                while j < m.len() && m[j].is_whitespace() {
                    j += 1;
                }
                if m.get(j) == Some(&'{')
                    && let Some(bclose) = closing(m, j)
                {
                    out.push((j, bclose + 1));
                    k = bclose + 1;
                    continue;
                }
            }
            k += 5;
            continue;
        }
        k += 1;
    }
    out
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

/// The production code of a source file: masked ([`mask`]), its test-only spans ([`exempt_spans`]) blanked (newlines
/// kept, so lines and columns hold).
pub(crate) fn production(text: &str) -> Vec<char> {
    let raw: Vec<char> = text.chars().collect();
    let mut m = mask(text);
    for (a, b) in exempt_spans(&raw, &m) {
        for c in &mut m[a..b] {
            if *c != '\n' {
                *c = ' ';
            }
        }
    }
    m
}

/// [`production`], cached per path during `cargo xtask static`.
pub(crate) fn production_cached(path: &Path, text: &str) -> std::sync::Arc<Vec<char>> {
    crate::repo_cache::get_or_init_derived(path, "waste_prod", || production(text))
}

/// Every reader call of one source file (`rel` its path from the workspace root): its [`production`] code, read line
/// by line for the enclosing functions and the calls.
#[cfg(test)]
pub(crate) fn scan(rel: &str, text: &str) -> Vec<Site> {
    scan_with(None, rel, text)
}

fn scan_with(path: Option<&Path>, rel: &str, text: &str) -> Vec<Site> {
    if rel == DEFINES || (!text.contains("strz") && !text.contains("wcsz") && !text.contains("whole") && !text.contains("text_at")) {
        return Vec::new();
    }
    let prod = match path {
        Some(p) => production_cached(p, text),
        None => std::sync::Arc::new(production(text)),
    };
    let masked: String = prod.iter().collect();
    let mut out = Vec::new();
    let mut depth: i64 = 0;
    // (name, depth outside its body, extern "C")
    let mut fns: Vec<(String, i64, bool)> = Vec::new();
    let mut pending_fn: Option<(String, bool)> = None;
    for (i, (code, raw)) in masked.lines().zip(text.lines()).enumerate() {
        let trimmed = code.trim();
        let before = depth;
        depth += code.matches('{').count() as i64 - code.matches('}').count() as i64;
        if !trimmed.is_empty() {
            if let Some(name) = fn_name(code) {
                pending_fn = Some((name, code.contains("extern \" \" fn") && raw.contains("extern \"C\" fn")));
            }
            if let Some((name, ext)) = pending_fn.take() {
                if code.contains('{') {
                    fns.push((name, before, ext));
                } else if !trimmed.ends_with(';') {
                    pending_fn = Some((name, ext));
                }
            }
            if rel != DEFINES {
                for reader in readers_in(code) {
                    let func = fns.last().map_or("?".to_string(), |f| f.0.clone());
                    let export = fns.iter().rev().find(|f| f.2).map(|f| f.0.clone());
                    out.push(Site { file: rel.to_string(), line: i + 1, func, export, reader });
                }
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
        let text = crate::repo_cache::read_to_string(&f).map_err(|e| format!("{rel}: {e}"))?;
        out.extend(scan_with(Some(&f), &rel, &text));
    }
    Ok(out)
}

fn collect_rs(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    if crate::repo_cache::read_dir_entries(dir).is_none() {
        return Err(format!("{}: cannot read directory", dir.display()));
    }
    crate::repo_cache::walk_ext(dir, &["rs"], out);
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
        if !READERS.iter().any(|(_, k)| *k == f[2]) && f[2] != "strz::len" && !ENGINE_KINDS.contains(&f[2]) {
            bad.push(format!("{SITES}:{}: `{}` is not a reader kind (strz, strz_opt, strz_mut, wcsz, strz::len, text_at; or a kind of xtask/src/engine_lint.rs: text-loop, tier-name)", i + 1, f[2]));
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
    /// `run<TAB>row<TAB>instructions per unit limit`
    Run { row: String, limit: f64 },
    /// `t0<TAB>row<TAB>instructions per call at T = 0` (release products only)
    Head { row: String, limit: f64 },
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
            (Some("run"), 3) => num(f[2]).map(|limit| Limit::Run { row: f[1].into(), limit }),
            (Some("t0"), 3) => num(f[2]).map(|limit| Limit::Head { row: f[1].into(), limit }),
            (Some("norow"), 3) if reason_problem(f[2]).is_none() => Some(Limit::NoRow { export: f[1].into(), reason: f[2].into() }),
            _ => None,
        };
        match item {
            Some(it) => {
                let key = match &it {
                    Limit::Tail { row, .. } => format!("tail {row}"),
                    Limit::Lock { row, .. } => format!("lock {row}"),
                    Limit::Run { row, .. } => format!("run {row}"),
                    Limit::Head { row, .. } => format!("t0 {row}"),
                    Limit::NoRow { export, .. } => format!("norow {export}"),
                };
                if !seen.insert(key.clone()) {
                    bad.push(format!("{at}: a second `{key}` line"));
                }
                out.push(it);
            }
            None => bad.push(format!("{at}: not `tail<TAB>row<TAB>limit<TAB>exports`, `run<TAB>row<TAB>limit`, `t0<TAB>row<TAB>limit`, `lock<TAB>row<TAB>limit` or `norow<TAB>export<TAB>reason` (a reason of 8 characters or more)")),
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
            Limit::Lock { .. } | Limit::Run { .. } | Limit::Head { .. } => {}
        }
    }
    let missing = parsing.iter().filter(|e| !covered.contains(*e) && !norow.contains(*e)).cloned().collect();
    let stale = norow.iter().filter(|e| !parsing.contains(*e) || covered.contains(*e)).cloned().collect();
    (missing, stale)
}

/// The run-time constructors a value known when the program is built must not reach: each scans or
/// copies and returns an error that `niji_kernel::kpath!` settles at compile time.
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
        let src = crate::repo_cache::read_to_string(f).map_err(|e| format!("{rel}: {e}"))?;
        if !LITERAL_CTORS.iter().any(|c| src.contains(c)) && !src.contains("KStr::lit") {
            continue;
        }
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
    let reasons = match parse_sites(&crate::repo_cache::read_to_string(&root.join(SITES)).map_err(|e| format!("{SITES}: {e}"))?) {
        Ok(r) => r,
        Err(bad) => return Err(bad.join("\n")),
    };
    let limits = match parse_limits(&crate::repo_cache::read_to_string(&root.join(LIMITS)).map_err(|e| format!("{LIMITS}: {e}"))?) {
        Ok(l) => l,
        Err(bad) => return Err(bad.join("\n")),
    };
    // The rows of the one-engine rules (engine_lint.rs, run by `purity`) share the list; they are not reader calls.
    let reasons: Vec<Reason> = reasons.into_iter().filter(|r| !ENGINE_KINDS.contains(&r.reader.as_str())).collect();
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

/// The counted program's output: tail rows (row -> (T = 0, T = 4000)), run rows (row -> (T = [`RUN_SHORT`],
/// T = [`RUN_LONG`])), calibration and locked rows. A tail row with a T = 1 point (`tail1`) is judged from T = 1, so
/// its slope is flatness in the tail; its T = 0 count has a `t0` bound and T = 1 minus T = 0 is only reported.
#[derive(Debug, Default)]
pub(crate) struct Counts {
    pub tail: BTreeMap<String, (f64, f64)>,
    pub tail1: BTreeMap<String, f64>,
    pub run: BTreeMap<String, (f64, f64)>,
    pub calib: Option<f64>,
    pub lock: BTreeMap<String, f64>,
}

pub(crate) fn parse_counts(text: &str, into: &mut Counts) -> Result<(), String> {
    for l in text.lines() {
        let f: Vec<&str> = l.split('\t').collect();
        let num = |s: &str| s.parse::<f64>().map_err(|_| format!("tailcost: bad number in `{l}`"));
        match f.as_slice() {
            ["tail", row, "1", v] => {
                into.tail1.insert(row.to_string(), num(v)?);
            }
            ["tail", row, t, v] => {
                let e = into.tail.entry(row.to_string()).or_insert((f64::NAN, f64::NAN));
                match *t {
                    "0" => e.0 = num(v)?,
                    "4000" => e.1 = num(v)?,
                    _ => return Err(format!("tailcost: unknown tail in `{l}`")),
                }
            }
            ["run", row, t, v] => {
                let e = into.run.entry(row.to_string()).or_insert((f64::NAN, f64::NAN));
                match t.parse::<f64>() {
                    Ok(x) if x == RUN_SHORT => e.0 = num(v)?,
                    Ok(x) if x == RUN_LONG => e.1 = num(v)?,
                    _ => return Err(format!("tailcost: unknown run length in `{l}`")),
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

/// A run row's instructions per unit from T = [`RUN_SHORT`] to T = [`RUN_LONG`].
pub(crate) fn per_unit(short: f64, long: f64) -> f64 {
    (long - short) / (RUN_LONG - RUN_SHORT)
}

/// The tail a row's slope is taken from: 1 when the program counted T = 1 for it, else 0.
pub(crate) fn tail_base(c: &Counts, row: &str, t0: f64) -> (u32, f64) {
    c.tail1.get(row).map_or((0, t0), |&v| (1, v))
}

/// The verdict of the counts against the limits: (red, notes, ok summary). `head_skip`: why the `t0` bounds are not
/// judged (they are set on release products; other products count a different T = 0).
pub(crate) fn judge(c: &Counts, limits: &[Limit], lock_skip: Option<&str>, head_skip: Option<&str>) -> (Vec<String>, Vec<String>, String) {
    let mut red = Vec::new();
    let mut notes = Vec::new();
    let mut tail_rows = BTreeSet::new();
    let mut run_rows = BTreeSet::new();
    let mut lock_rows = BTreeSet::new();
    let mut head_rows = BTreeSet::new();
    for l in limits {
        match l {
            Limit::Tail { row, limit, .. } => {
                tail_rows.insert(row.clone());
                match c.tail.get(row) {
                    None => red.push(format!("tail row `{row}` has a limit but {PROGRAM} counts no such row: remove the line or restore the row")),
                    Some((a, b)) if !(a.is_finite() && b.is_finite()) => red.push(format!("tail row `{row}`: the program printed only one of T = 0 and T = 4000")),
                    Some(&(a, b)) => {
                        let (t, base) = tail_base(c, row, a);
                        let slope = b - base;
                        let allowed = limit + TAIL_SLACK_ABS + TAIL_SLACK_REL * limit.abs();
                        if slope > allowed {
                            red.push(format!("tail row `{row}`: {slope:.1} instructions per call more at T = 4000 than at T = {t} ({base:.1} -> {b:.1}), over its limit {limit} (+{TAIL_SLACK_ABS} +{}%): the change reads input past what the result needs (pattern a/b/f, PERF-PATTERN-AUDIT INVENTORY.md)", TAIL_SLACK_REL * 100.0));
                        }
                    }
                }
            }
            Limit::Head { row, limit } => {
                head_rows.insert(row.clone());
                if head_skip.is_some() {
                    continue;
                }
                match c.tail.get(row).map(|t| t.0) {
                    None => red.push(format!("t0 row `{row}` has a bound but {PROGRAM} counts no such tail row")),
                    Some(a) if !a.is_finite() || a > limit + HEAD_SLACK_ABS + HEAD_SLACK_REL * limit.abs() => red.push(format!("t0 row `{row}`: {a:.1} instructions per call at T = 0, over its bound {limit} (+{HEAD_SLACK_ABS} +{}%): the call with no tail got slower", HEAD_SLACK_REL * 100.0)),
                    Some(_) => {}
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
            Limit::Run { row, limit } => {
                run_rows.insert(row.clone());
                match c.run.get(row).map(|&(a, b)| (a, b, per_unit(a, b))) {
                    None => red.push(format!("run row `{row}` has a limit but {PROGRAM} counts no such row: remove the line or restore the row")),
                    Some((_, _, u)) if !u.is_finite() => red.push(format!("run row `{row}`: the program printed only one of T = {RUN_SHORT} and T = {RUN_LONG}")),
                    Some((a, b, u)) => {
                        let allowed = limit + RUN_SLACK_ABS + RUN_SLACK_REL * limit.abs();
                        if u > allowed {
                            red.push(format!("run row `{row}`: {u:.2} instructions per unit from T = {RUN_SHORT} to T = {RUN_LONG} ({a:.1} -> {b:.1} per call), over its limit {limit} (+{RUN_SLACK_ABS} +{}%): cost that grows faster than linear, an engine re-reading units it read (D-4.74 GROW)", RUN_SLACK_REL * 100.0));
                        }
                    }
                }
            }
            Limit::NoRow { .. } => {}
        }
    }
    for row in c.tail.keys().filter(|r| !tail_rows.contains(*r)) {
        red.push(format!("tail row `{row}` of {PROGRAM} has no limit: add `tail<TAB>{row}<TAB><today's slope>\t<exports it covers>` to {LIMITS}"));
    }
    for row in c.tail1.keys().filter(|r| !head_rows.contains(*r)) {
        red.push(format!("tail row `{row}` is judged from T = 1 but has no T = 0 bound: add `t0<TAB>{row}<TAB><its T = 0 count on release products>` to {LIMITS}"));
    }
    if let Some(why) = head_skip {
        notes.push(format!("t0 bounds skipped: {why}"));
    }
    for row in c.run.keys().filter(|r| !run_rows.contains(*r)) {
        red.push(format!("run row `{row}` of {PROGRAM} has no limit: add `run<TAB>{row}<TAB><today's instructions per unit>` to {LIMITS}"));
    }
    if lock_skip.is_none() {
        for row in c.lock.keys().filter(|r| !lock_rows.contains(*r)) {
            red.push(format!("locked row `{row}` of {PROGRAM} has no limit: add `lock<TAB>{row}<TAB><today's count>` to {LIMITS}"));
        }
    }
    if let Some(why) = lock_skip {
        notes.push(format!("locked rows skipped: {why}"));
    }
    let ok = format!("{} tail rows, {} run rows and {} t0 rows within their limits{}; {}", tail_rows.len(), run_rows.len(), head_rows.len(), if head_skip.is_some() { " (t0 skipped)" } else { "" }, if lock_skip.is_some() { "locked rows skipped".to_string() } else { format!("{} locked rows within their limits (calibration {:.2})", lock_rows.len(), c.calib.unwrap_or(f64::NAN)) });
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

/// Why the `t0` bounds cannot be judged on the products in `target/niji` (`None`: release products, they can).
fn head_skip(root: &Path) -> Option<String> {
    match crate::so::built_profile(root) {
        Some(crate::so::Profile::Release) => None,
        Some(crate::so::Profile::Fast) => Some("fast-profile products; the bounds are release counts (NIJI_FULL_PROFILE=1 cargo xtask so)".into()),
        None => Some("products of unknown profile; the bounds are release counts (NIJI_FULL_PROFILE=1 cargo xtask so)".into()),
    }
}

/// The outcome of the counted check.
pub(crate) struct CountsVerdict {
    pub red: Vec<String>,
    pub notes: Vec<String>,
    pub ok: String,
}

/// `cargo xtask so` when the product cache holds the tree's set: a restore (its output in target/waste-so.log).
fn restore_products(root: &Path) -> Result<(), String> {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let log = root.join("target/waste-so.log");
    std::fs::create_dir_all(root.join("target")).map_err(|e| e.to_string())?;
    let f = std::fs::File::create(&log).map_err(|e| format!("{}: {e}", log.display()))?;
    let st = Command::new(&cargo).current_dir(root).args(["xtask", "so"]).stdout(f.try_clone().map_err(|e| e.to_string())?).stderr(f).status().map_err(|e| format!("cargo xtask so: {e}"))?;
    if !st.success() {
        return Err(format!("`cargo xtask so` failed ({st}; its output: {})", log.display()));
    }
    Ok(())
}

/// What precheck says when it does not count: how to count.
pub(crate) const NOT_COUNTED: &str = "`cargo xtask so && cargo xtask precheck --only waste-counts` builds them and counts (minutes); a gate run builds them too";

/// The counted check (precheck `waste-counts`): only on products the product cache holds (never a product build:
/// precheck stays cheap), then a stored pass or a count.
pub(crate) fn counts_check(root: &Path) -> Result<CountsVerdict, String> {
    match crate::so::products_current(root) {
        Err(why) => return Ok(CountsVerdict { red: vec![], notes: vec![format!("not counted: {why}; {NOT_COUNTED}")], ok: "not counted (no products of this tree)".into() }),
        Ok(crate::so::Have::Built) => {}
        Ok(crate::so::Have::Cached) => restore_products(root)?,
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
    let (red, notes, ok) = judge(&c, &limits, skip.as_deref(), head_skip(root).as_deref());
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
    println!("row\tkind\tlibniji short T\tlibniji long T\tslope, per unit or count\tlimit\treference");
    println!("# short/long T: tail rows 0/4000 (slope: the difference), run rows {RUN_SHORT}/{RUN_LONG} (per unit between them)");
    let limit_of = |kind: &str, want: &str| {
        limits.iter().find_map(|l| match l {
            Limit::Tail { row, limit, .. } if kind == "tail" && row == want => Some(limit.to_string()),
            Limit::Run { row, limit } if kind == "run" && row == want => Some(limit.to_string()),
            Limit::Head { row, limit } if kind == "t0" && row == want => Some(limit.to_string()),
            Limit::Lock { row, limit } if kind == "lock" && row == want => Some(limit.to_string()),
            _ => None,
        }).unwrap_or_else(|| "-".into())
    };
    for (row, &(a, b)) in &c.tail {
        let r = refc.as_ref().and_then(|(rc, _)| rc.tail.get(row)).map_or("-".into(), |(x, y)| format!("{:.1}", y - x));
        let (t, base) = tail_base(&c, row, a);
        let short = if t == 1 { format!("{base:.1} (T = 1)") } else { format!("{a:.1}") };
        println!("{row}\ttail\t{short}\t{b:.1}\t{:.1}\t{}\t{r}", b - base, limit_of("tail", row));
        if t == 1 {
            println!("{row}\tt0\t{a:.1}\t-\thead read (T = 1 minus T = 0, not bounded) {:.1}\t{}\t-", base - a, limit_of("t0", row));
        }
    }
    for (row, &(a, b)) in &c.run {
        let r = refc.as_ref().and_then(|(rc, _)| rc.run.get(row)).map_or("-".into(), |&(x, y)| format!("{:.2}", per_unit(x, y)));
        println!("{row}\trun\t{a:.1}\t{b:.1}\t{:.2}\t{}\t{r}", per_unit(a, b), limit_of("run", row));
    }
    for (row, v) in &c.lock {
        let r = refc.as_ref().and_then(|(rc, s)| if s.is_some() { None } else { rc.lock.get(row) }).map_or("-".into(), |v| format!("{v:.2}"));
        println!("{row}\tlock\t-\t-\t{v:.2}\t{}\t{r}", limit_of("lock", row));
    }
    println!("calibration: {}", c.calib.map_or("-".into(), |v| format!("{v:.2}")));
    let (red, notes, ok) = judge(&c, &limits, skip.as_deref(), head_skip(root).as_deref());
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

/// This module's checks of `cargo xtask static` (build.rs collects them; `static_list` sorts them by name).
pub(crate) const STATIC_CHECKS: &[(&str, crate::StaticCheck)] = &[
    ("measure-sites", static_check),
];

#[cfg(test)]
mod tests {
    use super::*;

    fn site(file: &str, func: &str, reader: &'static str) -> Site {
        Site { file: file.into(), line: 1, func: func.into(), export: None, reader }
    }

    #[test]
    fn the_scan_finds_reader_calls_with_their_function_and_export() {
        // no spec clause: tooling: the calls are attributed to the innermost fn, the export to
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
        // Literals and comments that span lines, raw strings and brace characters do not throw the depth off.
        let src = "fn m(p: *const i8) {\n    let s = \"a { b\n} \\\" strz(p) {\";\n    let r = r#\"x \" { strz(p) \"#;\n    let c = '{';\n    /* strz(p) /* nested */ { */\n    let _ = strz(p);\n}\nfn n(p: *const i8) { let _ = strz(p); }\n";
        let got: Vec<(usize, String)> = scan("x.rs", src).into_iter().map(|s| (s.line, s.func)).collect();
        assert_eq!(got, vec![(7, "m".into()), (9, "n".into())]);
    }

    #[test]
    fn selftest_and_test_code_is_exempt_but_not_its_negation() {
        // no spec clause: tooling: self-test-only uses are exempt. Production code in
        // the shapes the tree uses is never exempt: `not(selftest)`, the `else` of `if cfg!(feature = "selftest")`
        // (on its own lines or one line), a condition with `||`, `cfg_attr` (it keeps the item) and `any(..)` with a
        // production option.
        let src = r#"fn a(p: *const i8) {
    if cfg!(feature = "selftest") {
        let _ = strz(p);
    } else {
        let _ = strz(p);
    }
    if cfg!(feature = "selftest") { let _ = strz(p); } else { let _ = wcsz(p); }
    if cfg!(feature = "selftest") || p.is_null() { let _ = strz(p); }
    let _ = strz(p);
}
#[cfg(feature = "selftest")]
fn b(p: *const i8) {
    let _ = strz(p);
}
#[cfg(not(feature = "selftest"))]
fn c(p: *const i8) {
    let _ = strz(p);
}
#[cfg(test)]
mod tests {
    fn d(p: *const i8) { let _ = strz(p); }
}
#[cfg(all(feature = "selftest", not(niji_portable_scan)))]
let _ = wcsz(q);
#[cfg_attr(feature = "selftest", allow(dead_code))]
fn f(p: *const i8) { let _ = strz(p); }
#[cfg(any(feature = "selftest", niji_portable_scan))]
fn g(p: *const i8) { let _ = strz(p); }
#[cfg(any(test, feature = "selftest"))]
fn h<A, B>(p: *const i8) -> Result<(), B> { let _ = strz(p); }
fn e(p: *const i8) { let _ = strz(p); }
"#;
        let got: Vec<(usize, String)> = scan("x.rs", src).into_iter().map(|s| (s.line, s.func)).collect();
        assert_eq!(got, vec![(5, "a".into()), (7, "a".into()), (8, "a".into()), (9, "a".into()), (17, "c".into()), (26, "f".into()), (28, "g".into()), (31, "e".into())]);
    }

    #[test]
    fn the_definitions_module_is_not_scanned() {
        // no spec clause: tooling: strz.rs composes the readers; those are not uses.
        assert!(scan(DEFINES, "pub fn strz_opt(p: *const i8) { strz(p) }\n").is_empty());
    }

    #[test]
    fn sites_match_as_a_multiset_and_name_new_and_stale_lines() {
        // no spec clause: tooling: a second call in a listed function needs a second line;
        // a line with no call left is stale.
        let sites = vec![site("f.rs", "a", "strz"), site("f.rs", "a", "strz"), site("f.rs", "b", "wcsz")];
        let reasons = parse_sites("# c\nf.rs\ta\tstrz\tstrdup: copies the whole string\nf.rs\tc\tstrz\tINSTANCE: PERF-SPAN-CURSOR\n").unwrap();
        let (new, stale) = match_sites(&sites, &reasons);
        assert_eq!(new.iter().map(|s| (s.func.as_str(), s.reader)).collect::<Vec<_>>(), vec![("a", "strz"), ("b", "wcsz")]);
        assert_eq!(stale.iter().map(|r| r.func.as_str()).collect::<Vec<_>>(), vec!["c"]);
    }

    #[test]
    fn a_reason_line_needs_a_reason_and_a_known_reader() {
        // no spec clause: tooling: the reason format the red names.
        for bad in ["f.rs\ta\tstrz\t-\n", "f.rs\ta\tstrz\n", "f.rs\ta\tstrlen\tcopies the whole string\n", "f.rs\ta\tstrz\tINSTANCE: lower-case\n"] {
            assert!(parse_sites(bad).is_err(), "{bad:?} accepted");
        }
        assert!(parse_sites("f.rs\ta\tstrz::len\tSEED: in place before measure-sites\n").is_ok());
    }

    #[test]
    fn every_parsing_export_needs_a_row_or_a_reason() {
        // no spec clause: tooling: a new export holding a reader call without a tail row or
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
        // no spec clause: tooling: the slope limit, its slack, the locked limit, the run
        // rows' per-unit limit and its slack, and rows missing on either side.
        let limits = parse_limits("tail\tflat\t0\t-\ntail\tslope\t1000\t-\ntail\tgone\t0\t-\nlock\tmalloc_free_64\t0\nrun\tlinear\t25\nrun\tlost\t1\n").unwrap();
        let mut c = Counts::default();
        parse_counts("tail\tflat\t0\t140.0\ntail\tflat\t4000\t156.0\ntail\tslope\t0\t100\ntail\tslope\t4000\t1126.0\ntail\textra\t0\t1\ntail\textra\t4000\t1\ncalib\t1.00\nlock\tmalloc_free_64\t0.00\nrun\tlinear\t4000\t100000.0\nrun\tlinear\t100000\t2595000.0\nrun\tspare\t4000\t1\nrun\tspare\t100000\t1\n", &mut c).unwrap();
        assert!(parse_counts("run\tlinear\t200\t1\n", &mut Counts::default()).is_err());
        let (red, _, _) = judge(&c, &limits, None, None);
        assert_eq!(red.len(), 4, "{red:#?}");
        assert!(red[0].contains("`gone`") && red[1].contains("`lost`") && red[2].contains("`extra`") && red[3].contains("`spare`"), "{red:#?}");
        // 25.99 per unit is within the limit 25 plus its slack (26); 26.04 is red.
        c.run.insert("linear".into(), (100000.0, 2600000.0));
        let (red, _, _) = judge(&c, &limits, None, None);
        assert!(red.iter().any(|r| r.contains("`linear`") && r.contains("faster than linear")), "{red:#?}");
        c.tail.insert("flat".into(), (140.0, 157.0));
        c.lock.insert("malloc_free_64".into(), 1.0);
        let (red, _, _) = judge(&c, &limits, None, None);
        assert!(red.iter().any(|r| r.contains("`flat`")) && red.iter().any(|r| r.contains("malloc_free_64")), "{red:#?}");
        let (red, notes, _) = judge(&c, &limits, Some("no locked-op counter: x"), None);
        assert!(!red.iter().any(|r| r.contains("malloc_free_64")) && notes.len() == 1, "{red:#?}");
    }

    #[test]
    fn a_row_with_a_t1_point_is_judged_from_it_and_its_t0_has_its_own_bound() {
        // no spec clause: tooling: the slope from T = 1, the t0 bound and its slack, a T = 1 row
        // without a t0 bound, and the t0 bounds skipped on other than release products.
        let limits = parse_limits("tail\tflt\t70\t-\nt0\tflt\t350\n").unwrap();
        let mut c = Counts::default();
        parse_counts("tail\tflt\t0\t350.0\ntail\tflt\t1\t450.0\ntail\tflt\t4000\t536.0\n", &mut c).unwrap();
        // From T = 0 the slope would be 186 (red); from T = 1 it is 86, the limit 70 plus its slack (86.7).
        let (red, _, ok) = judge(&c, &limits, None, None);
        assert!(red.is_empty() && ok.contains("1 t0 rows"), "{red:#?}");
        c.tail.insert("flt".into(), (350.0, 537.0));
        let (red, _, _) = judge(&c, &limits, None, None);
        assert!(red.len() == 1 && red[0].contains("than at T = 1"), "{red:#?}");
        // T = 0 at 355.5 is the bound 350 plus its slack; 356 is red, unless the products are not release ones.
        c.tail.insert("flt".into(), (355.5, 536.0));
        assert!(judge(&c, &limits, None, None).0.is_empty());
        c.tail.insert("flt".into(), (356.0, 536.0));
        let (red, _, _) = judge(&c, &limits, None, None);
        assert!(red.len() == 1 && red[0].contains("`flt`") && red[0].contains("T = 0"), "{red:#?}");
        let (red, notes, _) = judge(&c, &limits, None, Some("fast-profile products"));
        assert!(red.is_empty() && notes.iter().any(|n| n.contains("t0 bounds skipped")), "{red:#?}");
        // A row judged from T = 1 needs a t0 bound.
        let (red, _, _) = judge(&c, &parse_limits("tail\tflt\t70\t-\n").unwrap(), None, None);
        assert!(red.iter().any(|r| r.contains("no T = 0 bound")), "{red:#?}");
    }

    #[test]
    fn the_counter_is_trusted_only_when_one_locked_add_reads_one() {
        // no spec clause: tooling: calibration 1.00 +- 0.05, and the event by vendor.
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
