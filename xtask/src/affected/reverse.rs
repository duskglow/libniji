//! Reverse attribution: which selection rule picked each failed test, and the replay of a past run.

use super::*;

/// A failed test as the gate names it (XTASK-AFFECTED-REVERSE): the text of a `FAILED: <id>` line of the summary
/// (`summary`, `failed_tests`: `crate::target name` for a test target, `crate name` for unit tests, `xtask::bin/xtask
/// name` or `xtask::<target> name` for xtask), or a conformance program (`conformance:<program>`, the `--only` form, or
/// a whole `conformance FAILED: <program>: <why>` line of `conformance_failures`). A leading `FAILED: ` is ignored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum FailedId {
    Xtask,
    Target(String, String),
    Lib(String),
    Conf(String),
}

impl FailedId {
    pub(super) fn parse(id: &str) -> FailedId {
        let id = id.trim();
        let id = id.strip_prefix("FAILED: ").unwrap_or(id);
        if let Some(rest) = id.strip_prefix("conformance FAILED: ").or_else(|| id.strip_prefix("conformance:")) {
            return FailedId::Conf(rest.split(':').next().unwrap_or_default().trim().to_string());
        }
        let bin = id.split_whitespace().next().unwrap_or_default();
        if bin.starts_with("xtask") {
            return FailedId::Xtask;
        }
        match bin.split_once("::") {
            // PRODUCTS-AREA-BINARIES: a test of an area binary belongs to its module's test set.
            Some((c, t)) => match crate::products_area::set_of_test(c, t, id.split_whitespace().nth(1).unwrap_or_default()) {
                Some((c, t)) => FailedId::Target(c, t),
                None => FailedId::Target(c.to_string(), t.to_string()),
            },
            None => FailedId::Lib(bin.to_string()),
        }
    }

    /// The `kind` field of the `--reverse` JSON.
    pub(super) fn kind(&self) -> &'static str {
        match self {
            FailedId::Xtask => "xtask",
            FailedId::Target(..) => "target",
            FailedId::Lib(_) => "lib",
            FailedId::Conf(_) => "conformance",
        }
    }
}

/// Why a selection holds a failed test.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Why {
    /// The selection escalated to FULL (it runs everything): the escalation reasons. Low confidence for attribution.
    Full(Vec<String>),
    /// The selection names the test's binary: the reason recorded with it (the rule that selected it).
    Rule(String),
}

/// THE membership rule of a failed test in a selection, for both directions (XTASK-AFFECTED-REVERSE): `replay` and
/// `--reverse` ask it, and `run_selection` runs exactly these items (`tests` by target, `libs` by `--lib`/`--bins`,
/// `xtask_tests`, `conf`), so a reverse attribution can never disagree with what the forward gate ran.
pub(super) fn selects(sel: &Selection, failed: &str) -> Option<Why> {
    if !sel.full.is_empty() {
        return Some(Why::Full(sel.full.clone()));
    }
    match FailedId::parse(failed) {
        FailedId::Xtask => (sel.xtask_tests || sel.xtask_narrowed()).then(||Why::Rule(sel.notes.first().cloned().unwrap_or_else(|| "the xtask unit tests".to_string()))),
        FailedId::Target(c, t) => sel.tests.get(&(c, t)).map(|w| Why::Rule(w.clone())),
        FailedId::Lib(c) => sel.libs.get(&c).map(|w| Why::Rule(w.clone())),
        FailedId::Conf(n) => sel.conf.get(&n).map(|w| Why::Rule(w.clone())),
    }
}

/// Is a failed test (see [`FailedId`]) in the selection?
pub(super) fn covers(sel: &Selection, failed: &str) -> bool {
    selects(sel, failed).is_some()
}

/// One branch's claim on a failed test (`--reverse`).
#[derive(Debug)]
pub(super) struct Hit {
    pub(super) branch: String,
    /// Every reason is an escalation to FULL: the branch selects everything, so the claim is low confidence.
    pub(super) full: bool,
    /// (file, rule, the rule is an escalation to FULL)
    pub(super) reasons: Vec<(String, String, bool)>,
}

/// The attribution of one failed test (`--reverse`).
#[derive(Debug)]
pub(super) struct Attribution {
    pub(super) test: String,
    pub(super) kind: &'static str,
    pub(super) hits: Vec<Hit>,
}

/// XTASK-AFFECTED-REVERSE: for each failed test, the branches whose changed files select it in `tier`, through the
/// forward selection itself (`select_tier`, then [`selects`]). A branch that selects the test is explained file by
/// file (each file's own selection; the rules are per file, so the union is the branch's selection); should no single
/// file select it, the reason is the branch's combined selection, under the file name `(the branch's files together)`.
pub(super) fn reverse(repo: &Repo, failed: &[String], branches: &[(String, Vec<String>)], tier: Tier) -> (Vec<Attribution>, Vec<bool>) {
    // GATE-DEV-NO-FULL: attribution keeps the escalations FULL (a branch the train's FULL gate covers may break any
    // test), whatever a per-fix gate of the tier ran.
    let select_tier = |repo: &Repo, files: &[String], tier: Tier| select_with(repo, files, false, tier, false);
    let combined: Vec<Selection> = branches.iter().map(|(_, files)| select_tier(repo, files, tier)).collect();
    // Per-file selections, computed only for a branch that selects some failed test.
    let mut per_file: Vec<Option<Vec<Selection>>> = branches.iter().map(|_| None).collect();
    let mut out = Vec::new();
    for id in failed {
        let mut hits = Vec::new();
        for (b, (name, files)) in branches.iter().enumerate() {
            let Some(why) = selects(&combined[b], id) else { continue };
            let sels = per_file[b].get_or_insert_with(|| files.iter().map(|f| select_tier(repo, std::slice::from_ref(f), tier)).collect());
            let mut reasons: Vec<(String, String, bool)> = files.iter().zip(sels.iter()).filter_map(|(f, s)| selects(s, id).map(|w| (f.clone(), w))).map(|(f, w)| why_row(f, w)).collect();
            if reasons.is_empty() {
                reasons.push(why_row("(the branch's files together)".to_string(), why));
            }
            let full = reasons.iter().all(|r| r.2);
            hits.push(Hit { branch: name.clone(), full, reasons });
        }
        out.push(Attribution { test: id.clone(), kind: FailedId::parse(id).kind(), hits });
    }
    (out, combined.iter().map(|s| !s.full.is_empty()).collect())
}

pub(super) fn why_row(file: String, why: Why) -> (String, String, bool) {
    match why {
        Why::Full(r) => (file, format!("FULL: {}", r.join("; ")), true),
        Why::Rule(r) => (file, r, false),
    }
}

/// A JSON string literal.
pub(super) fn json_str(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

/// The `--reverse` JSON (shape in [`REVERSE_HELP`]), one object, keys in a fixed order.
pub(super) fn reverse_json(tier: Tier, branches: &[(String, Vec<String>)], branch_full: &[bool], atts: &[Attribution]) -> String {
    let tier = format!("{tier:?}").to_lowercase();
    let bs: Vec<String> = branches.iter().zip(branch_full).map(|((n, f), full)| format!("{{\"name\":{},\"files\":{},\"full\":{full}}}", json_str(n), f.len())).collect();
    let mut fs = Vec::new();
    for a in atts {
        let hs: Vec<String> = a
            .hits
            .iter()
            .map(|h| {
                let rs: Vec<String> = h.reasons.iter().map(|(f, r, full)| format!("{{\"file\":{},\"rule\":{},\"full\":{full}}}", json_str(f), json_str(r))).collect();
                format!("{{\"branch\":{},\"confidence\":\"{}\",\"full\":{},\"reasons\":[{}]}}", json_str(&h.branch), if h.full { "low" } else { "high" }, h.full, rs.join(","))
            })
            .collect();
        fs.push(format!("{{\"test\":{},\"kind\":\"{}\",\"branches\":[{}]}}", json_str(&a.test), a.kind, hs.join(",")));
    }
    let un: Vec<String> = atts.iter().filter(|a| a.hits.is_empty()).map(|a| json_str(&a.test)).collect();
    format!("{{\"version\":1,\"tier\":\"{tier}\",\"branches\":[{}],\"failed\":[{}],\"unattributed\":[{}]}}\n", bs.join(","), fs.join(","), un.join(","))
}

/// The `--reverse` human summary (stderr): one line per failed test.
pub(super) fn reverse_summary(tier: Tier, branches: &[(String, Vec<String>)], branch_full: &[bool], atts: &[Attribution]) -> String {
    let fulls: Vec<&str> = branches.iter().zip(branch_full).filter(|(_, f)| **f).map(|((n, _), _)| n.as_str()).collect();
    let mut out = format!("affected --reverse ({tier:?}): {} failed tests, {} branches", atts.len(), branches.len());
    if !fulls.is_empty() {
        out.push_str(&format!("; escalating to FULL (select everything, low confidence): {}", fulls.join(", ")));
    }
    out.push('\n');
    for a in atts {
        if a.hits.is_empty() {
            out.push_str(&format!("  {}: no branch selects it\n", a.test));
            continue;
        }
        let hs: Vec<String> = a
            .hits
            .iter()
            .map(|h| if h.full { format!("{} (low: FULL)", h.branch) } else { format!("{} (high: {})", h.branch, h.reasons.iter().filter(|r| !r.2).map(|r| r.0.as_str()).collect::<Vec<_>>().join(", ")) })
            .collect();
        out.push_str(&format!("  {}: {}\n", a.test, hs.join("; ")));
    }
    out
}

/// The failed test ids in a gate log or summary (`--failed-from`): the text after `FAILED: ` at the start of a line,
/// and whole `conformance FAILED: ...` lines; every other line (`STEP FAILED:`, counts, panics) is skipped.
pub(super) fn failed_ids_of(log: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for l in log.lines().map(str::trim_end) {
        let id = if let Some(t) = l.strip_prefix("FAILED: ") {
            t.trim().to_string()
        } else if let Some(c) = l.strip_prefix("conformance FAILED: ") {
            format!("conformance:{}", c.split(':').next().unwrap_or_default().trim())
        } else {
            continue;
        };
        if !id.is_empty() && !out.contains(&id) {
            out.push(id);
        }
    }
    out
}

/// A branch's changed-file list (`--branch <name>=<path>`): one repository path per line; blank lines and `#` lines
/// are skipped.
pub(super) fn branch_files(text: &str) -> Vec<String> {
    text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).map(String::from).collect()
}

pub(super) fn counts(sel: &Selection) -> String {
    if sel.full.is_empty() { format!("{}t/{}c/{}l", sel.tests.len(), sel.conf.len(), sel.libs.len()) } else { "FULL".to_string() }
}

/// GATE-TIER replay proof: `records` holds `LOG <name>` / `FILES <path>...` / `FAILS <line>|<line>|...` (the output of
/// `work/GATE-TIER/failures.sh` over the gate logs). For each record with changed files, the tier's selection is
/// computed on THIS tree and every `FAILED: <test>` line is checked to be inside it. Returns the report and the
/// number of misses. A record without files is an `--only` run (not a gate) and is skipped.
pub fn replay(repo: &Repo, records: &str, tier: Tier) -> (String, usize) {
    let (mut out, mut misses) = (String::new(), 0);
    let (mut log, mut files): (String, Vec<String>) = (String::new(), Vec::new());
    let (mut gates, mut fails_seen, mut tests_tier, mut tests_wide, mut full_tier, mut flaky) = (0, 0, 0, 0, 0, 0);
    let (mut conf_tier, mut conf_wide) = (0, 0);
    // `FLAKE <test>` lines: known flakes (tracked as their own tasks), counted apart, never a miss.
    let flakes: Vec<&str> = records.lines().filter_map(|l| l.strip_prefix("FLAKE ")).map(str::trim).filter(|f| !f.is_empty()).collect();
    for line in records.lines() {
        if let Some(l) = line.strip_prefix("LOG ") {
            log = l.trim().to_string();
        } else if let Some(f) = line.strip_prefix("FILES") {
            files = f.split_whitespace().map(String::from).collect();
        } else if let Some(fails) = line.strip_prefix("FAILS") {
            if files.is_empty() {
                out.push_str(&format!("{log}: no changed files (an --only run, not a gate): skipped\n"));
                continue;
            }
            gates += 1;
            // GATE-DEV-NO-FULL: an escalation still covers everything here (the train's FULL gate runs it).
            let sel = select_with(repo, &files, false, tier, false);
            let wide = select_tier(repo, &files, Tier::Wide);
            if sel.full.is_empty() {
                tests_tier += sel.tests.len();
                tests_wide += wide.tests.len();
                conf_tier += sel.conf.len();
                conf_wide += wide.conf.len();
            } else {
                full_tier += 1;
            }
            let mut notes = Vec::new();
            for f in fails.split('|').map(str::trim).filter(|f| !f.is_empty()) {
                if let Some(t) = f.strip_prefix("FAILED: ") {
                    fails_seen += 1;
                    if !covers(&sel, t) && flakes.iter().any(|fl| t.contains(fl)) {
                        flaky += 1;
                        notes.push(format!("outside, known flake {t}"));
                    } else if !covers(&sel, t) {
                        misses += 1;
                        notes.push(format!("MISS {t}"));
                    }
                } else if f.contains("conformance (") {
                    notes.push(format!("conformance program not named in the log ({f})"));
                }
            }
            out.push_str(&format!("{log}: files={} {tier:?}={} wide={}{}{}\n", files.len(), counts(&sel), counts(&wide), if notes.is_empty() { "" } else { " | " }, notes.join("; ")));
            files.clear();
        }
    }
    out.push_str(&format!("replay {tier:?}: {gates} gates, {fails_seen} FAILED lines, {misses} misses, {flaky} outside but known flakes; test targets selected over the narrowed gates {tests_tier} ({tier:?}) vs {tests_wide} (wide), conformance programs {conf_tier} vs {conf_wide}; {full_tier} FULL\n"));
    (out, misses)
}
