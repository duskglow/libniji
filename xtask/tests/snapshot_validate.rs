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
