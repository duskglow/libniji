//! The code-health ratchet (CONTRIBUTING.md, "Code health"): what a branch may not make worse against its merge base,
//! and the per-site rules that need no base. Each finding names its site and its fix. A row of [`ACCEPTED`] (signal,
//! fingerprint, reason, story) is the written reason that accepts it:
//! - a per-site rule (an allow without a reason, an untagged tier function or memo static) is accepted by any row;
//! - a change against the base (a count that rises, a function or file that grows, a shortcut pair) only by a row the
//!   branch adds or edits (not on the base as it is), so an accepted site that grows again needs a new reason.
//!
//! The base is the merge base: an improvement that lands is the next branch's base, so the bound tightens by itself.

use std::collections::{BTreeMap, BTreeSet};

use super::{Report, Site};

/// The accepted findings, relative to the repository.
pub(crate) const ACCEPTED: &str = "validation/code-health-accepted.tsv";

/// The rollout switch (D-X.233): until it is true, precheck and static print the findings as notes.
pub(crate) const ENFORCED: bool = false;

/// Gated as a per-area count: (signal, counts functions). A function signal's new site adds 1; a line signal's new or
/// grown site adds its lines.
const COUNTED: &[(&str, bool)] = &[
    ("long_fns", true),
    ("branchy_fns", true),
    ("deep_fns", true),
    ("renamed_copy_lines", false),
    ("long_lines", false),
];

/// Rules every site must meet, with or without a base: the reason or tag is in the code, or a row accepts the site.
const PER_SITE: &[&str] = &["allows_no_reason", "tier_fns_untagged", "memo_statics_untagged"];

/// The signals a row may name: the counted ones, the per-site ones, and the growth rules.
fn row_signal(s: &str) -> bool {
    let growth = matches!(s, "grown_fns" | "huge_files" | "shortcut_pairs");
    growth || COUNTED.iter().any(|(c, _)| *c == s) || PER_SITE.contains(&s)
}

/// One row of [`ACCEPTED`].
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Row {
    pub signal: String,
    pub fp: String,
    pub reason: String,
    pub story: String,
}

/// The rows of an accepted file: tab-separated `signal fingerprint reason story`; `#` lines and the header skipped.
pub(crate) fn parse(text: &str) -> Result<Vec<Row>, String> {
    let mut out = Vec::new();
    for (k, l) in text.lines().enumerate() {
        if l.trim().is_empty() || l.starts_with('#') || l.starts_with("signal\t") {
            continue;
        }
        let f: Vec<&str> = l.split('\t').collect();
        if f.len() != 4 || f.iter().any(|x| x.trim().is_empty()) {
            let want = "want 4 tab-separated fields: signal, fingerprint, reason, story";
            return Err(format!("{ACCEPTED}:{}: {want}", k + 1));
        }
        if !row_signal(f[0]) {
            return Err(format!("{ACCEPTED}:{}: `{}` is no gated signal", k + 1, f[0]));
        }
        let [signal, fp, reason, story] = [f[0], f[1], f[2], f[3]].map(str::to_string);
        out.push(Row { signal, fp, reason, story });
    }
    Ok(out)
}

/// A site that breaks a rule, and how to fix it.
#[derive(Debug)]
pub(crate) struct Finding {
    pub signal: &'static str,
    pub fp: String,
    pub at: String,
    pub what: String,
    pub fix: String,
}

impl Finding {
    pub(crate) fn line(&self) -> String {
        format!(
            "{} {} ({}): {}; fix: {}, or accept it with a row `{}<TAB>{}<TAB><reason><TAB><story>` in {ACCEPTED}",
            self.signal, self.fp, self.at, self.what, self.fix, self.signal, self.fp
        )
    }
}

fn at(s: &Site) -> String {
    format!("{}:{}", s.path, s.line)
}

/// Tier and memo tags are a library rule; `xtask` keeps only the allow rule.
fn applies(s: &Site) -> bool {
    PER_SITE.contains(&s.signal) && (s.signal == "allows_no_reason" || s.area != "xtask")
}

/// The base-free rules: every allow carries a reason, every library tier function and memo static its tag, unless a
/// row accepts the site. Returns the findings and the notes (rows whose site is gone).
pub(crate) fn per_site(head: &Report, rows: &[Row]) -> (Vec<Finding>, Vec<String>) {
    let ok: BTreeSet<(&str, &str)> = rows.iter().map(|r| (r.signal.as_str(), r.fp.as_str())).collect();
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    for s in head.sites.iter().filter(|s| applies(s)) {
        seen.insert((s.signal, s.fp.as_str()));
        if ok.contains(&(s.signal, s.fp.as_str())) {
            continue;
        }
        let (what, fix) = match s.signal {
            "allows_no_reason" => (
                format!("`allow`/`expect` of `{}` without a reason", s.note),
                "add `reason = \"...\"` to the attribute, or remove it when the lint no longer fires".to_string(),
            ),
            "tier_fns_untagged" => (
                "a tier-named function without a TIER tag".to_string(),
                "add `// TIER(<engine it fronts>): <why; the measured row>` above it, or name it for what it does"
                    .into(),
            ),
            _ => (
                "a memo static without a MEMO tag".to_string(),
                "add `// MEMO(<inputs it is keyed on>): <why>` above it".to_string(),
            ),
        };
        out.push(Finding { signal: s.signal, fp: s.fp.clone(), at: at(s), what, fix });
    }
    let notes = rows
        .iter()
        .filter(|r| PER_SITE.contains(&r.signal.as_str()) && !seen.contains(&(r.signal.as_str(), r.fp.as_str())))
        .map(|r| format!("{ACCEPTED}: row `{} {}` accepts no site now: remove it", r.signal, r.fp))
        .collect();
    (out, notes)
}

/// (signal, fingerprint) -> summed value and the first site.
fn by_fp<'a>(rep: &'a Report, signal: &str) -> BTreeMap<&'a str, (usize, &'a Site)> {
    let mut m: BTreeMap<&str, (usize, &Site)> = BTreeMap::new();
    for s in rep.sites.iter().filter(|s| s.signal == signal) {
        m.entry(s.fp.as_str()).and_modify(|e| e.0 += s.value).or_insert((s.value, s));
    }
    m
}

/// The fix a counted signal names for a new or grown site.
fn count_fix(signal: &str, v: usize) -> String {
    match signal {
        "long_fns" => format!("split it (now {v} code lines; the bound is {})", super::LONG_FN),
        "branchy_fns" => format!("split it or use a table (now {v} decisions; the bound is {})", super::BRANCHY_FN),
        "deep_fns" => {
            format!("return early or extract the inner loop (now depth {v}; the bound is {})", super::DEEP_FN)
        }
        "renamed_copy_lines" => "share one function for the copied lines".into(),
        _ => format!("wrap the lines at {} characters", super::LONG_LINE),
    }
}

/// The comparison against the merge base. `fresh`: rows the branch adds or edits (not on the base).
pub(crate) fn against(base: &Report, head: &Report, base_rows: &[Row], rows: &[Row]) -> Vec<Finding> {
    let old: BTreeSet<&Row> = base_rows.iter().collect();
    let fresh: BTreeSet<(&str, &str)> =
        rows.iter().filter(|r| !old.contains(r)).map(|r| (r.signal.as_str(), r.fp.as_str())).collect();
    let accepted = |signal: &str, fp: &str| fresh.contains(&(signal, fp));
    let mut out = Vec::new();
    counted(base, head, &accepted, &mut out);
    grown_fns(base, head, &accepted, &mut out);
    grown_sites(base, head, &accepted, &mut out);
    out
}

/// 1. A rise in an area's count: the new and grown sites that explain it, less those a fresh row accepts.
fn counted(base: &Report, head: &Report, accepted: &dyn Fn(&str, &str) -> bool, out: &mut Vec<Finding>) {
    for &(signal, per_fn) in COUNTED {
        let (b, h) = (by_fp(base, signal), by_fp(head, signal));
        for area in head.areas.keys() {
            let rise = head.get(area, signal) as i64 - base.get(area, signal) as i64;
            if rise <= 0 {
                continue;
            }
            let mut left = rise;
            let mut cause = Vec::new();
            for (fp, (v, s)) in h.iter().filter(|(_, (_, s))| s.area == *area) {
                let was = b.get(fp).map(|x| x.0);
                let adds = match was {
                    None if per_fn => 1,
                    None => *v,
                    Some(w) if !per_fn && *v > w => v - w,
                    _ => 0,
                };
                if adds == 0 {
                    continue;
                }
                if accepted(signal, fp) {
                    left -= adds as i64;
                } else {
                    cause.push((*fp, *v, was, *s));
                }
            }
            if left <= 0 {
                continue;
            }
            let total = format!("{area} {signal} {} -> {}", base.get(area, signal), head.get(area, signal));
            if cause.is_empty() {
                let fix = format!("find the site with `cargo xtask health --list {signal}`");
                out.push(Finding { signal, fp: area.clone(), at: area.clone(), what: total.clone(), fix });
            }
            for (fp, v, was, s) in cause {
                let what = match was {
                    None => format!("new site ({total})"),
                    Some(w) => format!("grown {w} -> {v} ({total})"),
                };
                out.push(Finding { signal, fp: fp.to_string(), at: at(s), what, fix: count_fix(signal, v) });
            }
        }
    }
}

/// 2. A function already over a threshold grows in lines or decisions.
fn grown_fns(base: &Report, head: &Report, accepted: &dyn Fn(&str, &str) -> bool, out: &mut Vec<Finding>) {
    for (fp, h) in &head.over {
        let Some(b) = base.over.get(fp) else { continue };
        if (h.lines > b.lines || h.decisions > b.decisions) && !accepted("grown_fns", fp) {
            let what = format!(
                "over a threshold and grown: {} -> {} lines, {} -> {} decisions",
                b.lines, h.lines, b.decisions, h.decisions
            );
            let fix = "move the new part into a function of its own (it may not grow), or split it".to_string();
            out.push(Finding { signal: "grown_fns", fp: fp.clone(), at: format!("{}:{}", h.path, h.line), what, fix });
        }
    }
}

/// 3. A file crosses the huge-file bound, or one over it grows; 4. a new shortcut pair or new rare-side calls.
fn grown_sites(base: &Report, head: &Report, accepted: &dyn Fn(&str, &str) -> bool, out: &mut Vec<Finding>) {
    for signal in ["huge_files", "shortcut_pairs"] {
        let b = by_fp(base, signal);
        for (fp, (v, s)) in by_fp(head, signal) {
            let was = b.get(fp).map(|x| x.0);
            if was.is_some_and(|w| w >= v) || accepted(signal, fp) {
                continue;
            }
            let (what, fix) = if signal == "huge_files" {
                let what = match was {
                    None => format!("now {v} code lines (the bound is {})", super::HUGE_FILE),
                    Some(w) => format!("over the bound and grown: {w} -> {v} code lines"),
                };
                (what, "split the file into modules".to_string())
            } else {
                let (idiom, rare) = fp.split_once('/').unwrap_or((fp, fp));
                let what = match was {
                    None => format!("new pair: {}", s.note),
                    Some(w) => format!("{rare} call sites {w} -> {v} ({})", s.note),
                };
                (what, format!("call `{idiom}` (the idiom), not `{rare}`"))
            };
            out.push(Finding { signal, fp: fp.to_string(), at: at(s), what, fix });
        }
    }
}
