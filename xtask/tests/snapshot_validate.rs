//! SNAPSHOT-VALIDATE-SCRIPT: the snapshot validation driver (`tools/snapshot/validate.py`) and its data
//! (`tools/snapshot/steps.toml`, `tools/snapshot/allowed.toml`) are checked by its Python suite,
//! `tools/snapshot/test_validate.py`: one test per harness defect of the hand-run snapshots (kit copies that lost
//! links and `logs-*` inputs, evidence in RAM, NODATA passing as rc 0, waiting subshells, a bash script under sh,
//! label lists a substitution missed) and the judging (rules, masks, rows, recorded and new differences, the verdict
//! line). This test runs that suite, so a change to the tool or its data is gated like code.
//!
//! Trace: no spec clause (release tooling).

use std::path::PathBuf;
use std::process::Command;

#[test]
fn snapshot_validate_suite_passes() {
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
    let suite = repo.join("tools/snapshot/test_validate.py");
    let out = Command::new("python3").arg("-I").arg(&suite).current_dir(&repo).output().expect("run python3 on tools/snapshot/test_validate.py");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "tools/snapshot/test_validate.py failed:\n{stderr}");
    let ran = stderr.lines().find_map(|l| l.strip_prefix("Ran ").and_then(|r| r.split(' ').next()).and_then(|n| n.parse::<u32>().ok()));
    assert!(ran.is_some_and(|n| n >= 20), "the suite ran {ran:?} tests (at least 20 expected):\n{stderr}");
}

// CDIFF-RERUN-ON-SIGNAL: the configure diff the cdiff step runs (`handoff/configure-diff/`) reruns a differing package
// once when a conftest behind its difference ended by a signal, keeps a row only if the rerun still differs, and keeps
// the differing packages' probe tars. Its suite `handoff/configure-diff/test_rerun.py` proves that on a recorded
// config.log pair. Trace: no spec clause (release tooling).
/// The tool files the suite exercises (named here so `cargo xtask affected` selects this test when one changes).
const TOOL: [&str; 9] = [
    "handoff/configure-diff/after.sh",
    "handoff/configure-diff/diff.py",
    "handoff/configure-diff/extract.py",
    "handoff/configure-diff/signals.py",
    "handoff/configure-diff/test_rerun.py",
    "handoff/configure-diff/testdata/getcwd.stock.config.log",
    "handoff/configure-diff/testdata/getcwd.killed.config.log",
    "handoff/configure-diff/testdata/real.stock.config.log",
    "handoff/configure-diff/testdata/real.niji.config.log",
];

#[test]
fn configure_diff_rerun_suite_passes() {
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
    for f in TOOL {
        assert!(repo.join(f).is_file(), "{f} is missing");
    }
    let suite = repo.join("handoff/configure-diff/test_rerun.py");
    let out = Command::new("python3").arg("-I").arg(&suite).current_dir(&repo).output().expect("run python3 on test_rerun.py");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "handoff/configure-diff/test_rerun.py failed:\n{stderr}");
    let ran = stderr.lines().find_map(|l| l.strip_prefix("Ran ").and_then(|r| r.split(' ').next()).and_then(|n| n.parse::<u32>().ok()));
    assert!(ran.is_some_and(|n| n >= 5), "the suite ran {ran:?} tests (5 expected):\n{stderr}");
}
