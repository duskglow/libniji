//! A test that skips because its tool is missing says so (MSGFMT-SILENT-PASS): `skip_note::skipped` writes
//! its line to the real stderr (libtest does not capture that, so `cargo test` shows it for a passing
//! test) and to the file `NIJI_SKIP_LOG` names (what `cargo xtask nextest` collects), `skip_note::measured`
//! writes a cost test's measured number there the same way (COST-TEST-COUNTS: a passing run records it), and
//! `skip_note::missing` answers yes for the tools `NIJI_FORCE_NO_TOOLS` names and no for a tool that
//! exists. The checks run a child copy of this test binary, so the environment is the test's own.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing, clippy::arithmetic_side_effects, missing_docs)]

#[path = "support/skip_note.rs"]
mod skip_note;
// A second copy as a `_products` module, as an area binary of niji-products includes it (PRODUCTS-AREA-BINARIES):
// its lines name that module (the former target), not this binary.
#[allow(clippy::duplicate_mod)]
#[path = "support/skip_note.rs"]
mod probe_products;
use std::io::Write;
use std::process::Command;

const CHILD: &str = "NIJI_SKIP_NOTE_CHILD";

/// Not a test of its own: the child side. Does nothing unless the parent set `CHILD`.
#[test]
fn child_probe() {
    // Trace: no spec clause (test-harness behaviour; owner rule 2026-10-21, no avoidable environment dependence).
    if std::env::var_os(CHILD).is_none() {
        return;
    }
    let answer = format!("sh={} msgfmt-forced-or-absent={} nosuchtool={}\n", skip_note::missing("sh"), skip_note::missing("msgfmt"), skip_note::missing("niji-no-such-tool-xyz"));
    let _ = std::io::stdout().write_all(answer.as_bytes());
    skip_note::skipped("no msgfmt (probe)");
    skip_note::measured("probe pair: 7 instructions (bound 9)");
    skip_note::bounded("probe pair, release", 9950, 10000, "ratio in 1/10000");
    probe_products::skipped("no gencat (area probe)");
    probe_products::measured("area probe: 3 calls (bound 4)");
}

/// Run the child with `envs`; (its stdout, its stderr, the skip log's text).
fn run_child(tag: &str, envs: &[(&str, &str)]) -> (String, String, String) {
    std::fs::create_dir_all(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let log = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("skip-note-{tag}-{}.log", std::process::id()));
    let _ = std::fs::remove_file(&log);
    let mut cmd = Command::new(std::env::current_exe().unwrap());
    cmd.args(["child_probe", "--exact"]).env(CHILD, "1").env("NIJI_SKIP_LOG", &log).env_remove("NIJI_FORCE_NO_TOOLS");
    for (k, v) in envs {
        cmd.env(k, v);
    }
    let o = cmd.output().unwrap();
    assert!(o.status.success(), "the child failed: {}", String::from_utf8_lossy(&o.stderr));
    let text = std::fs::read_to_string(&log).unwrap_or_default();
    let _ = std::fs::remove_file(&log);
    (String::from_utf8_lossy(&o.stdout).into_owned(), String::from_utf8_lossy(&o.stderr).into_owned(), text)
}

#[test]
fn a_skip_prints_one_line_and_is_logged() {
    // Trace: no spec clause (test-harness behaviour; owner rule 2026-10-21, no avoidable environment dependence).
    let (_, err, log) = run_child("line", &[]);
    let want = "SKIPPED skip_note_visible: no msgfmt (probe)\n";
    let count = "COUNT skip_note_visible: probe pair: 7 instructions (bound 9)\n";
    let bounded = "COUNT skip_note_visible: child_probe [probe pair, release]: 9950 of 10000 (headroom 50, 0.50%); ratio in 1/10000\n";
    let area = "SKIPPED probe_products: no gencat (area probe)\nCOUNT probe_products: area probe: 3 calls (bound 4)\n";
    assert_eq!(err.lines().filter(|l| l.starts_with("SKIPPED ")).count(), 2, "stderr: {err}");
    assert!(err.contains(want), "stderr: {err}");
    assert!(err.contains(count), "a measured count is printed like a skip (COST-TEST-COUNTS); stderr: {err}");
    assert!(err.contains(bounded), "a bounded count names its test, value, bound and headroom (HOT-TEXT-COUNTS-ON-PASS); stderr: {err}");
    assert!(err.contains(area), "a copy in a `_products` module names that module, not the binary; stderr: {err}");
    assert_eq!(log, format!("{want}{count}{bounded}{area}"), "the skip log records the skips and the measured counts, in order");
}

#[test]
fn forcing_a_tool_missing_does_not_touch_the_others() {
    // Trace: no spec clause (test-harness behaviour; owner rule 2026-10-21, no avoidable environment dependence).
    let (out, _, _) = run_child("force", &[("NIJI_FORCE_NO_TOOLS", "msgfmt, gencat")]);
    assert!(out.contains("sh=false msgfmt-forced-or-absent=true nosuchtool=true"), "stdout: {out}");
    let (out, _, _) = run_child("force-other", &[("NIJI_FORCE_NO_TOOLS", "gencat,cc")]);
    assert!(out.contains("sh=false "), "a tool that exists and is not named is never missing; stdout: {out}");
    let (out, _, _) = run_child("force-sh", &[("NIJI_FORCE_NO_TOOLS", "sh")]);
    assert!(out.contains("sh=true "), "stdout: {out}");
}

#[test]
fn an_existing_tool_is_never_missing() {
    // Trace: no spec clause (test-harness behaviour; owner rule 2026-10-21, no avoidable environment dependence).
    let (out, _, _) = run_child("plain", &[]);
    assert!(out.contains("sh=false "), "stdout: {out}");
    assert!(out.contains("nosuchtool=true\n"), "a tool that does not exist is missing; stdout: {out}");
}

#[test]
fn a_bounded_count_shows_its_headroom_never_rounded_up() {
    // Trace: no spec clause (gate tooling, HOT-TEXT-COUNTS-ON-PASS: headroom visible on a pass).
    assert_eq!(skip_note::bounded_line("t", "w", 13288, 13182, ""), "t [w]: 13288 of 13182 (headroom -106, -0.80%)", "over the bound: negative headroom");
    assert_eq!(skip_note::bounded_line("t", "w", 1, 3, "d"), "t [w]: 1 of 3 (headroom 2, 66.66%); d", "66.666...% truncates, never rounds up");
    assert_eq!(skip_note::bounded_line("t", "w", 9901, 10000, ""), "t [w]: 9901 of 10000 (headroom 99, 0.99%)");
    assert_eq!(skip_note::bounded_line("t", "w", 0, 0, ""), "t [w]: 0 of 0 (headroom 0, 0.00%)", "a zero bound: no division");
    // Ruling #9998: an exact ratchet at its bound is its normal state (no headroom, so no WARN); under it, the line
    // asks for the bound to come down; over it, the bounded line with its negative headroom (warned).
    assert_eq!(skip_note::ratchet_line("t", "w", 25, 25, "d"), "t [w]: 25 of 25 (at its ratchet); d");
    assert_eq!(skip_note::ratchet_line("t", "w", 23, 25, ""), "t [w]: 23 of 25 (2 under its ratchet: lower the bound to 23)");
    assert_eq!(skip_note::ratchet_line("t", "w", 26, 25, ""), "t [w]: 26 of 25 (headroom -1, -4.00%)", "over a ratchet: warned");
}
