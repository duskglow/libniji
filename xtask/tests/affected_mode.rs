//! XTASK-AFFECTED-EXPLICIT: `cargo xtask affected` has no default mode. The binary is run as a gate runs it: without
//! `--list` or `--run` it must exit 2 with the one-line usage naming both (a gate that forgot `--run` used to list the
//! selection, run nothing and exit 0); `--list` prints the selection and exits 0. That `--run` runs the selection is
//! checked in the unit tests of xtask affected (`affected_run_runs_the_selection_and_list_does_not`), where the
//! runner can be replaced: a real run from inside `cargo test` would start cargo again on the same target directory.
//!
//! Trace: no spec clause (test-harness tooling).

use std::process::Command;

fn affected(args: &[&str]) -> (Option<i32>, String, String) {
    xtask(&[&["affected"][..], args].concat())
}

fn xtask(args: &[&str]) -> (Option<i32>, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_xtask"))
        .args(args)
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .env_remove("AFFECTED_BASE")
        .output()
        .expect("run the xtask binary");
    (out.status.code(), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
}

/// The docs file passed to `--files`, built at run time: this file passes it as an argument and never reads it, and
/// written as a quoted path it would make this file its reader for `cargo xtask affected` (XTASK-AFFECTED-TOOL-TESTS).
fn docs_file() -> String {
    ["docs", "plants.md"].join("/")
}

#[test]
fn affected_without_a_mode_exits_2_with_the_usage() {
    // Trace: no spec clause (test-harness tooling; XTASK-AFFECTED-EXPLICIT).
    let docs = docs_file();
    for args in [&[][..], &["--files", docs.as_str()][..], &["--base", "origin/next", "--tier", "direct"][..]] {
        let (code, stdout, stderr) = affected(args);
        assert_eq!(code, Some(2), "affected {args:?}: stdout {stdout:?} stderr {stderr:?}");
        let lines: Vec<&str> = stderr.lines().collect();
        assert_eq!(lines.len(), 1, "affected {args:?}: one usage line, got {stderr:?}");
        assert!(lines[0].starts_with("usage: cargo xtask affected") && lines[0].contains("--list") && lines[0].contains("--run"), "{stderr:?}");
        assert!(stdout.is_empty(), "affected {args:?}: nothing listed or run, got {stdout:?}");
    }
}

#[test]
fn an_unknown_or_missing_command_fails_and_help_succeeds() {
    // Trace: no spec clause (test-harness tooling; XTASK-UNKNOWN-CMD-FAILS). A gate step naming a command xtask does
    // not dispatch must be red, never a pass for a check that never ran: the usage goes to stderr, the exit is 2.
    for args in [&["no-such-command"][..], &["fork-lock"][..], &[][..]] {
        let (code, stdout, stderr) = xtask(args);
        assert_eq!(code, Some(2), "xtask {args:?}: stdout {stdout:?} stderr {stderr:?}");
        assert!(stderr.contains("usage: cargo xtask <") && stdout.is_empty(), "xtask {args:?}: the usage on stderr only, got {stdout:?} / {stderr:?}");
    }
    for args in [["help"], ["--help"], ["-h"]] {
        let (code, stdout, stderr) = xtask(&args);
        assert_eq!(code, Some(0), "xtask {args:?}: stderr {stderr:?}");
        assert!(stdout.starts_with("usage: cargo xtask <") && stderr.is_empty(), "xtask {args:?}: the usage on stdout, got {stdout:?} / {stderr:?}");
    }
}

#[test]
fn affected_list_prints_the_selection_and_exits_0() {
    // Trace: no spec clause (test-harness tooling; XTASK-AFFECTED-EXPLICIT).
    let docs = docs_file();
    let (code, stdout, stderr) = affected(&["--files", &docs, "--list"]);
    assert_eq!(code, Some(0), "stdout {stdout:?} stderr {stderr:?}");
    assert!(stdout.contains("tier: Direct") && stdout.contains(&format!("{docs}: docs only")), "{stdout}");
    assert!(!stdout.contains("--- summary"), "--list must not run the selection: {stdout}");
}

#[test]
fn affected_list_and_run_together_are_refused() {
    // Trace: no spec clause (test-harness tooling; XTASK-AFFECTED-EXPLICIT).
    let (code, stdout, stderr) = affected(&["--files", &docs_file(), "--list", "--run"]);
    assert_eq!(code, Some(1), "stdout {stdout:?} stderr {stderr:?}");
    assert!(stderr.contains("--list and --run together") && stdout.is_empty(), "{stderr}");
}
