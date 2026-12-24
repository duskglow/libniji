//! Output: the per-area table, `--list`, `--json`, `--tsv`, and the `--base` comparison.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use super::{Report, SIGNALS, Site};

/// Signals with sites a branch can make worse (gated by the code-health ratchet); the others are listed for a reviewer.
const SITE_SIGNALS: &[&str] = &[
    "long_fns",
    "branchy_fns",
    "deep_fns",
    "renamed_copy_lines",
    "exact_copy_lines",
    "long_lines",
    "huge_files",
    "allows_no_reason",
    "tier_fns_untagged",
    "memo_statics_untagged",
    "shortcut_pairs",
];

/// Short column heads for the table, in [`SIGNALS`] order.
const HEADS: &[&str] = &[
    "files", "code", "fns", "long", "branchy", "deep", "renamed", "exact", "longln", "hugefile", "allows", "noreason",
    "tier", "untagged", "memo", "untagged", "shortcut", "unref", "testonly", "history", "restate", "longcmt", "gen",
];

fn row(out: &mut String, name: &str, value: impl Fn(&str) -> usize) {
    let _ = write!(out, "{name:<14}");
    for (s, h) in SIGNALS.iter().zip(HEADS) {
        let _ = write!(out, " {:>w$}", value(s), w = h.len().max(5));
    }
    out.push('\n');
}

pub(crate) fn table(rep: &Report) -> String {
    let mut out = format!("{:<14}", "area");
    for h in HEADS {
        let _ = write!(out, " {h:>5}");
    }
    out.push('\n');
    let mut areas: Vec<&String> = rep.areas.keys().filter(|a| *a != "xtask").collect();
    areas.sort_by_key(|a| std::cmp::Reverse(rep.get(a, "code_lines")));
    for a in areas {
        row(&mut out, a, |s| rep.get(a, s));
    }
    row(&mut out, "LIBRARY", |s| rep.library(s));
    row(&mut out, "xtask", |s| rep.get("xtask", s));
    let twins = rep.sites.iter().filter(|s| s.signal == "name_twins").count();
    let _ = writeln!(
        out,
        "name twins across areas: {twins}. Sites: `cargo xtask health --list <signal>` \
         (a column's signal name, or name_twins)."
    );
    out
}

pub(crate) fn list(rep: &Report, signal: &str) -> Result<(), String> {
    if !SIGNALS.contains(&signal) && signal != "name_twins" {
        return Err(format!("health: unknown signal `{signal}` (one of {}, name_twins)", SIGNALS.join(", ")));
    }
    for s in rep.sites.iter().filter(|s| s.signal == signal) {
        println!("{:>6}  {}:{}  {}  {}", s.value, s.path, s.line, s.fp, s.note);
    }
    Ok(())
}

/// One row per area (sorted), then `LIBRARY`; columns in [`SIGNALS`] order.
pub(crate) fn tsv(rep: &Report) -> String {
    let mut out = format!("area\t{}\n", SIGNALS.join("\t"));
    let mut line = |name: &str, v: &dyn Fn(&str) -> usize| {
        let cols: Vec<String> = SIGNALS.iter().map(|s| v(s).to_string()).collect();
        let _ = writeln!(out, "{name}\t{}", cols.join("\t"));
    };
    for a in rep.areas.keys() {
        line(a, &|s| rep.get(a, s));
    }
    line("LIBRARY", &|s| rep.library(s));
    out
}

fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            c if (c as u32) < 0x20 => {
                let _ = write!(o, "\\u{:04x}", c as u32);
            }
            c => o.push(c),
        }
    }
    o
}

pub(crate) fn json(rep: &Report) -> String {
    let counts =
        |m: &dyn Fn(&str) -> usize| SIGNALS.iter().map(|s| format!("\"{s}\": {}", m(s))).collect::<Vec<_>>().join(", ");
    let mut out = String::from("{\n \"thresholds\": {");
    let _ = writeln!(
        out,
        "\"long_fn\": {}, \"branchy_fn\": {}, \"deep_fn\": {}, \"long_line\": {}, \"huge_file\": {}, \
         \"exact_window\": {}, \"renamed_window\": {}}},",
        super::LONG_FN,
        super::BRANCHY_FN,
        super::DEEP_FN,
        super::LONG_LINE,
        super::HUGE_FILE,
        super::EXACT_WINDOW,
        super::RENAMED_WINDOW
    );
    let _ = writeln!(out, " \"library\": {{{}}},", counts(&|s| rep.library(s)));
    let areas: Vec<String> =
        rep.areas.keys().map(|a| format!("  \"{}\": {{{}}}", esc(a), counts(&|s| rep.get(a, s)))).collect();
    let _ = writeln!(out, " \"areas\": {{\n{}\n }},", areas.join(",\n"));
    let sites: Vec<String> = rep
        .sites
        .iter()
        .map(|s| {
            format!(
                "  {{\"signal\": \"{}\", \"area\": \"{}\", \"fp\": \"{}\", \"path\": \"{}\", \
                 \"line\": {}, \"value\": {}, \"note\": \"{}\"}}",
                s.signal, esc(&s.area), esc(&s.fp), esc(&s.path), s.line, s.value, esc(&s.note)
            )
        })
        .collect();
    let _ = write!(out, " \"sites\": [\n{}\n ]\n}}\n", sites.join(",\n"));
    out
}

/// `git archive <ref>` of the measured trees, unpacked into a new temporary directory (no checkout).
pub(crate) fn base_tree(root: &Path, r: &str) -> Result<PathBuf, String> {
    let dir = std::env::temp_dir().join(format!("niji-health-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut git = Command::new("git")
        .current_dir(root)
        .args(["archive", "--format=tar", r, "--", "crates", "csys/src", "xtask"])
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| format!("git archive: {e}"))?;
    let tar = Command::new("tar")
        .arg("-x")
        .arg("-C")
        .arg(&dir)
        .stdin(git.stdout.take().ok_or("git archive: no stdout")?)
        .status();
    let git_ok = git.wait().map(|s| s.success()).unwrap_or(false);
    if !git_ok || !tar.map(|s| s.success()).unwrap_or(false) {
        let _ = std::fs::remove_dir_all(&dir);
        return Err(format!("health: cannot unpack `{r}` (git archive | tar failed)"));
    }
    Ok(dir)
}

/// (signal, fingerprint) -> summed value, for the site signals.
fn by_fp(rep: &Report) -> BTreeMap<(&'static str, &str), (usize, &Site)> {
    let mut m: BTreeMap<(&'static str, &str), (usize, &Site)> = BTreeMap::new();
    for s in rep.sites.iter().filter(|s| SITE_SIGNALS.contains(&s.signal)) {
        m.entry((s.signal, s.fp.as_str())).and_modify(|e| e.0 += s.value).or_insert((s.value, s));
    }
    m
}

/// Per-area changes of every signal, then the site signals' new and grown sites, matched by fingerprint.
pub(crate) fn diff(base: &Report, head: &Report, r: &str) -> String {
    let mut out = format!("\nagainst {r}:\n");
    let mut areas: Vec<&String> = base.areas.keys().chain(head.areas.keys()).collect();
    areas.sort();
    areas.dedup();
    let mut changed = false;
    for a in &areas {
        for s in SIGNALS {
            let (b, h) = (base.get(a, s), head.get(a, s));
            if b != h {
                changed = true;
                let _ = writeln!(out, "  {a:<14} {s:<22} {b} -> {h} ({:+})", h as i64 - b as i64);
            }
        }
    }
    if !changed {
        out.push_str("  no per-area change\n");
    }
    let old = by_fp(base);
    for ((signal, fp), (v, site)) in by_fp(head) {
        match old.get(&(signal, fp)) {
            None => {
                let _ = writeln!(out, "  new   {signal:<22} {fp} ({v}) {}:{}", site.path, site.line);
            }
            Some((was, _)) if *was < v => {
                let _ = writeln!(out, "  grown {signal:<22} {fp} ({was} -> {v}) {}:{}", site.path, site.line);
            }
            Some(_) => {}
        }
    }
    out
}
