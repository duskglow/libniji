use super::*;

#[test]
fn default_base_honours_the_env_and_falls_back_to_main() {
    assert_eq!(default_base(None), "origin/main");
    assert_eq!(default_base(Some(String::new())), "origin/main");
    assert_eq!(default_base(Some("  ".into())), "origin/main");
    assert_eq!(default_base(Some("origin/opt/lv3".into())), "origin/opt/lv3");
}

fn opts(args: &[&str]) -> Result<Opts, String> {
    parse_args(&args.iter().map(|a| a.to_string()).collect::<Vec<_>>(), "origin/main".into())
}

// XTASK-AFFECTED-EXPLICIT: no default mode. Without --list or --run there is no mode (main exits 2 with USAGE; the
// binary's exit status is checked in xtask/tests/affected_mode.rs); --replay needs neither; both together are refused.
#[test]
fn affected_requires_list_or_run() {
    // Trace: no spec clause (test-harness tooling; XTASK-AFFECTED-EXPLICIT).
    assert_eq!(opts(&[]).unwrap().mode(), None);
    assert_eq!(opts(&["--base", "origin/next", "--tier", "direct", "--files", "docs/plants.md"]).unwrap().mode(), None);
    assert_eq!(opts(&["--list"]).unwrap().mode(), Some(Mode::List));
    assert_eq!(opts(&["--files", "a.rs", "--run", "--base", "x"]).unwrap().mode(), Some(Mode::Run));
    assert_eq!(opts(&["--replay", "records.txt"]).unwrap().mode(), Some(Mode::List));
    let both = opts(&["--list", "--run"]).unwrap_err();
    assert!(both.contains("--list and --run together"), "{both}");
    assert!(USAGE.contains("--list") && USAGE.contains("--run") && !USAGE.contains('\n'), "{USAGE}");
}

// XTASK-AFFECTED-EXPLICIT: --run hands the selection to the runner, --list does not.
#[test]
fn affected_run_runs_the_selection_and_list_does_not() {
    // Trace: no spec clause (test-harness tooling; XTASK-AFFECTED-EXPLICIT).
    for (flag, want_runs) in [("--run", 1), ("--list", 0)] {
        let o = opts(&["--files", "docs/plants.md", flag]).unwrap();
        let mut runs = 0;
        let mut seen_docs_note = false;
        let mut rec = |_: &Path, _: &Repo, sel: &Selection, exports: bool, _: usize| -> Result<(), String> {
            runs += 1;
            seen_docs_note = sel.notes.iter().any(|n| n.starts_with("docs/plants.md: docs only")) && sel.no_escalation() && !exports;
            Ok(())
        };
        execute(&root(), &o, o.mode().unwrap(), &mut rec).unwrap();
        assert_eq!(runs, want_runs, "{flag}");
        assert_eq!(seen_docs_note, want_runs == 1, "{flag}: the runner got the docs-only selection");
    }
    let mut fail = |_: &Path, _: &Repo, _: &Selection, _: bool, _: usize| -> Result<(), String> { Err("a selected test failed".into()) };
    let o = opts(&["--files", "docs/plants.md", "--run"]).unwrap();
    assert_eq!(execute(&root(), &o, Mode::Run, &mut fail).unwrap_err(), "a selected test failed");
}

// REPEAT-BUILD-ONCE: `--run --repeat 3` hands the selection to the runner three times, numbered 1, 2, 3 (run 1
// builds, the later runs reuse it: `run_selection` keys its build on the number); a failed run fails the command
// and is named by its number; without --repeat the runner runs once, as run 1.
#[test]
fn repeat_runs_the_selection_n_times_and_names_a_failed_run() {
    // Trace: no spec clause (test-harness tooling; REPEAT-BUILD-ONCE).
    for (args, want) in [(&["--files", "docs/plants.md", "--run", "--repeat", "3"][..], vec![1, 2, 3]), (&["--files", "docs/plants.md", "--run"][..], vec![1])] {
        let o = opts(args).unwrap();
        let mut runs = Vec::new();
        let mut rec = |_: &Path, _: &Repo, _: &Selection, _: bool, run: usize| -> Result<(), String> {
            runs.push(run);
            Ok(())
        };
        execute(&root(), &o, Mode::Run, &mut rec).unwrap();
        assert_eq!(runs, want, "{args:?}");
    }
    let o = opts(&["--only", "xtask", "--run", "--repeat", "3"]).unwrap();
    let mut runs = Vec::new();
    let mut second_fails = |_: &Path, _: &Repo, _: &Selection, _: bool, run: usize| -> Result<(), String> {
        runs.push(run);
        if run == 2 { Err("a selected test failed".into()) } else { Ok(()) }
    };
    let e = execute(&root(), &o, Mode::Run, &mut second_fails).unwrap_err();
    assert_eq!(runs, [1, 2, 3], "a failed run does not stop the later ones");
    assert_eq!(e, "repeat: 1 of 3 runs failed (runs 2)");
    // Only run 1 writes the log every reader of `target/affected.log` reads.
    assert_eq!((run_log_name(1).as_str(), run_log_name(2).as_str()), ("affected.log", "affected.run2.log"));
    // What `run_selection` does in each run: run 1 builds the products a selection needs and runs the checks; the
    // later runs build nothing and check nothing (the premise: every run rebuilt the traced products).
    assert!(builds_in_run(1, true) && !builds_in_run(1, false) && checks_in_run(1));
    for run in [2, 3, MAX_REPEAT] {
        assert!(!builds_in_run(run, true) && !checks_in_run(run), "run {run} rebuilds or rechecks");
    }
    // A FULL selection is refused before anything runs: its `cargo xtask test` would build the products every run.
    let o = opts(&["--files", "docs/plants.md", "--tier", "full", "--run", "--repeat", "2"]).unwrap();
    let mut never = |_: &Path, _: &Repo, _: &Selection, _: bool, _: usize| -> Result<(), String> { panic!("a FULL selection was run under --repeat") };
    let e = execute(&root(), &o, Mode::Run, &mut never).unwrap_err();
    assert!(e.starts_with("--repeat: the selection escalated to FULL"), "{e}");
    // The flag's shape: a count from 1 to MAX_REPEAT, with --run only.
    for bad in [&["--run", "--repeat", "0"][..], &["--run", "--repeat", "x"], &["--run", "--repeat"], &["--list", "--repeat", "2"], &["--repeat", "2"], &["--replay", "r.txt", "--repeat", "2"]] {
        assert!(opts(bad).is_err(), "{bad:?} was accepted");
    }
    assert_eq!(opts(&["--repeat", "5", "--run"]).unwrap().repeat, Some(5));
}

// TOOLS-7 (1): a failed step's FULL output lands in target/<name> (only that step's, not earlier steps'), and a
// stale file from an earlier run is replaced; a passing step leaves its (short) output there too.
#[test]
fn skipped_lines_are_counted_with_their_repeats() {
    // Trace: no spec clause (test-harness reporting; TEST-SILENT-SKIPS).
    let log = "SKIPPED a: no cc\n  SKIPPED b: no msgfmt (x2)\nSKIPPED lines: 9 (x)\nskipped: old\nSKIPPED (as wanted): no cc\n";
    assert_eq!(count_skips(log), 3);
}

#[test]
fn near_edge_lines_from_every_step_reach_the_summary_once() {
    // Trace: no spec clause (test-harness reporting; HOT-TEXT-COUNTS-ON-PASS). The fixture holds a bound forced
    // near its edge in the nextest summary (twice, from two steps) and a layout bin 56 bytes under its budget.
    let count = "WARN near the edge (under 1% headroom): COUNT h: t [x]: 13100 of 13182 (headroom 82, 0.62%)";
    let bin = "WARN near the edge (under 1% of a 65536-byte window left): window bin 0: 64456 bytes of 64512 (headroom 56)";
    let log = format!("noise\n  {count}\nlayout: WINDOW-BIN-BYTES:   {bin}\n  {count}\nCOUNT h: t [far]: 5 of 100 (headroom 95, 95.00%)\n");
    assert_eq!(near_edge_report(&log), format!("WARN lines: 2 (bounds near the edge: under 1% headroom; not a failure)\n  {count}\n  {bin}\n"));
    assert_eq!(near_edge_report("COUNT h: t [far]: 5 of 100 (headroom 95, 95.00%)\n"), "", "nothing near the edge, no WARN heading");
}

#[test]
fn step_saving_keeps_the_whole_output_of_the_failed_step() {
    let root = std::env::temp_dir().join(format!("xtask-stepsave-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("target")).unwrap();
    let log = root.join("target").join("affected.log");
    fs::write(root.join("target").join("clippy.log"), "STALE").unwrap();
    assert!(step(&root, &log, "earlier step", Command::new("sh").args(["-c", "echo earlier-output"])));
    let mut cmd = Command::new("sh");
    cmd.args(["-c", "echo 'error: first'; echo '  --> a.rs:1:1'; echo 'error: second'; echo '  --> b.rs:2:2' >&2; exit 1"]);
    assert!(!step_saving(&root, &log, "clippy --workspace", &mut cmd, "clippy.log"));
    let saved = fs::read_to_string(root.join("target").join("clippy.log")).unwrap();
    for want in ["== clippy --workspace", "error: first", "error: second", "b.rs:2:2"] {
        assert!(saved.contains(want), "missing {want:?} in {saved:?}");
    }
    assert!(!saved.contains("STALE") && !saved.contains("earlier-output"), "{saved:?}");
    let _ = fs::remove_dir_all(&root);
}

/// GATE-BOUNDED-PARALLEL: a step that marks `own` and waits for `other`, within an iteration budget (a hang guard,
/// not a time bound); it fails unless the other step ran at the same time, then exits `rc`.
fn rendezvous(own: &str, other: &str, rc: u8) -> Command {
    let mut c = Command::new("sh");
    c.args(["-c", &format!("echo out-{own}; touch {own}; i=0; while [ ! -f {other} ] && [ $i -lt 3000 ]; do sleep 0.01; i=$((i+1)); done; [ -f {other} ] || exit 9; exit {rc}")]);
    c
}

// The products build and the xtask tests run side by side (each waits for the other), the verdict is that of the
// two steps run one after the other, and each step's output stays in one piece in the run's log, each step's own
// log kept.
#[test]
fn the_products_and_the_xtask_tests_run_side_by_side_with_their_own_verdicts_and_logs() {
    // Trace: no spec clause (gate tooling; GATE-BOUNDED-PARALLEL, AFFECTED-LAYOUT-ROWS-2).
    for (prc, trc) in [(0u8, 0u8), (1, 0), (0, 1)] {
        let root = std::env::temp_dir().join(format!("xtask-beside-{}-{prc}{trc}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("target")).unwrap();
        let log = root.join("target").join("affected.log");
        let steps = vec![RunStep::new("products (cargo xtask so)", rendezvous("p", "t", prc), None, false), RunStep::new(XTASK_BESIDE_LABEL, rendezvous("t", "p", trc), Some("xtask"), false)];
        let got: Vec<Outcome> = run_steps(&root, &log, steps, 2, 4).into_iter().map(|(_, o, _)| o).collect();
        let want = |rc: u8| if rc == 0 { Outcome::Ok } else { Outcome::Failed };
        assert_eq!(got, [want(prc), want(trc)], "products rc {prc}, tests rc {trc}");
        let text = fs::read_to_string(&log).unwrap();
        let side = fs::read_to_string(root.join("target").join(STEP_LOGS).join("001.log")).unwrap();
        assert!(side.starts_with(&format!("== {XTASK_BESIDE_LABEL}\nout-t\n")) && !side.contains("out-p"), "{side:?}");
        assert!(text.starts_with("== products (cargo xtask so)\nout-p\n") && text.contains(&side) && text.ends_with(&side), "{text:?}");
        assert_eq!(text.contains("STEP FAILED: products"), prc != 0, "{text:?}");
        assert_eq!(side.contains(&format!("STEP FAILED: {XTASK_BESIDE_LABEL}")), trc != 0, "{side:?}");
        let _ = fs::remove_dir_all(&root);
    }
}

fn sh_step(label: &str, script: &str) -> RunStep<'static> {
    let mut c = Command::new("sh");
    c.args(["-c", script]);
    RunStep::new(label, c, None, false)
}

/// `sh` text that waits (an iteration budget: a hang guard, not a time bound) until `file` exists, else exits `rc`.
fn wait_for(file: &str, rc: u8) -> String {
    format!("i=0; while [ ! -f {file} ] && [ $i -lt 3000 ]; do sleep 0.01; i=$((i+1)); done; [ -f {file} ] || exit {rc}")
}

// AFFECTED-LAYOUT-ROWS-2: a step starts only after the steps it needs have ended, a step that needs none runs
// beside them, and the run's log and console read in the steps' order whatever order they end in; a step that
// needs a later one fails instead of hanging the run.
#[test]
fn steps_start_after_the_steps_they_need_and_read_in_their_order() {
    // Trace: no spec clause (gate tooling; AFFECTED-LAYOUT-ROWS-2).
    let root = std::env::temp_dir().join(format!("xtask-steps-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("target")).unwrap();
    let log = root.join("target").join("affected.log");
    let a = sh_step("a", &format!("echo out-a; touch a; {}; touch a.done", wait_for("c", 9)));
    let mut b = sh_step("b", "[ -f a.done ] || exit 7; echo out-b");
    b.after.push(0);
    let c = sh_step("c", &format!("touch c; {}; echo out-c", wait_for("a", 9)));
    let got = run_steps(&root, &log, vec![a, b, c], 3, 4);
    assert!(got.iter().all(|(_, o, _)| *o == Outcome::Ok), "{got:?}");
    let text = fs::read_to_string(&log).unwrap();
    let at = |s: &str| text.find(s).unwrap_or_else(|| panic!("{s:?} not in {text:?}"));
    assert!(at("== a\nout-a\n") < at("== b\nout-b\n") && at("== b\nout-b\n") < at("== c\nout-c\n"), "{text:?}");
    // A step that needs a later step: it fails, named in the log, and the others still run.
    let mut first = sh_step("first", "echo out-first");
    first.after.push(1);
    let got = run_steps(&root, &log, vec![first, sh_step("second", "echo out-second")], 2, 4);
    assert_eq!(got.iter().map(|(_, o, _)| *o).collect::<Vec<_>>(), [Outcome::Failed, Outcome::Ok]);
    let text = fs::read_to_string(&log).unwrap();
    assert!(text.contains("STEP FAILED: first: it waits for a step that does not come before it") && !text.contains("out-first") && text.contains("out-second"), "{text:?}");
    let _ = fs::remove_dir_all(&root);
}

// D-X.257: among the steps ready at once, the one with the longest recorded chain starts first, not the first in
// step order; the run records each step's time for the next.
#[test]
fn ready_steps_start_longest_recorded_chain_first() {
    // Trace: no spec clause (gate tooling; D-X.257).
    let root = std::env::temp_dir().join(format!("xtask-order-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("target")).unwrap();
    // `long`'s recorded time is one no run of it can measure, so the rewritten file shows whether this run's replaced it.
    fs::write(root.join("target").join(STEP_TIMES), "1.0\tshort\n1000000000.0\tlong\n20.0\tmid\n").unwrap();
    let log = root.join("target").join("affected.log");
    // With two slots `short` gets one only when `long` or `mid` has ended. Each of them ends only after the other
    // has marked its start, so both marks exist by then, however the threads are scheduled.
    let short = sh_step("short", "[ -f long.started ] && [ -f mid.started ] || exit 7");
    let mid = sh_step("mid", &format!("touch mid.started; {}", wait_for("long.started", 9)));
    let long = sh_step("long", &format!("touch long.started; {}", wait_for("mid.started", 9)));
    let got = run_steps(&root, &log, vec![short, mid, long], 2, 4);
    assert!(got.iter().all(|(_, o, _)| *o == Outcome::Ok), "{got:?} {}", fs::read_to_string(&log).unwrap_or_default());
    let times = parse_step_times(&fs::read_to_string(root.join("target").join(STEP_TIMES)).unwrap());
    assert_eq!(times.keys().map(String::as_str).collect::<Vec<_>>(), ["long", "mid", "short"]);
    assert_ne!(times["long"], 1e9, "the run's own time replaces the recorded one: {times:?}");
    let _ = fs::remove_dir_all(&root);
}

// D-X.257: a chain is a step's time plus the longest chain that needs it; ties and untimed runs keep step order;
// a count in a label does not make a new key; only the commands known to need nothing (or only built products)
// leave the serial tail.
#[test]
fn the_order_comes_from_the_recorded_chains_and_the_commands_from_their_needs() {
    // Trace: no spec clause (gate tooling; D-X.257).
    // 0 products, 1 beside it, 2 and 3 after the products, 4 after 2.
    let after = vec![vec![], vec![], vec![0], vec![0], vec![2]];
    let chain = chain_lengths(&after, &[100.0, 150.0, 10.0, 60.0, 40.0]);
    assert_eq!(chain, [160.0, 150.0, 50.0, 60.0, 40.0]);
    assert_eq!(start_order(&chain), [0, 1, 3, 2, 4]);
    assert_eq!(start_order(&chain_lengths(&after, &[0.0; 5])), [0, 1, 2, 3, 4], "no times: step order");
    let keys: Vec<String> = ["a", "b", "c"].map(String::from).to_vec();
    let times = parse_step_times("10\ta\n30\tb\nbad line\n-1\tc\nNaN\tc\n");
    assert_eq!(step_estimates(&keys, &times), [10.0, 30.0, 20.0], "an untimed step: the mean of the timed ones");
    assert_eq!(step_estimates(&keys, &BTreeMap::new()), [0.0; 3]);
    assert_eq!(parse_step_times(&step_times_text(&times)), times);
    assert_eq!(step_time_key("conformance (167 programs)"), step_time_key("conformance (53 programs)"));
    assert_eq!(step_time_key("test -p niji-math (native)"), "test -p niji-math (native)");
    for (c, need) in [("fuzz-check", CmdNeed::Nothing), ("tables --check", CmdNeed::Nothing), ("math-gen --check", CmdNeed::Nothing), ("kernel-index --check", CmdNeed::Nothing), ("remez --check a.fit b.fit", CmdNeed::Nothing), ("static", CmdNeed::Products), ("so", CmdNeed::Builds), ("so --x", CmdNeed::Tail), ("math-gen", CmdNeed::Tail), ("website", CmdNeed::Tail), ("symgap", CmdNeed::Tail), (LAYOUT_CHECK, CmdNeed::Tail), ("static --x", CmdNeed::Tail)] {
        assert_eq!(cmd_need(c), need, "{c}");
    }
    let log = "== a\nout-a\n== conformance (2 programs)\nconformance: FAIL x (status 1)\n== b\nout-b\n";
    assert_eq!(step_text(log, "conformance (2 programs)"), "conformance: FAIL x (status 1)\n");
    assert_eq!(step_text(log, "b"), "out-b\n");
    assert_eq!(step_text(log, "none"), "");
}

// D-X.257: a step that reads the products starts after every step that writes them, whichever step that is: a
// selection of `so` and `static` alone builds the products in the products step (`so` gets no second step) and runs
// `static` after it; with a command in the serial tail (which may write them) `static` runs there, in its order.
#[test]
fn a_step_that_reads_the_products_waits_for_every_step_that_writes_them() {
    // Trace: no spec clause (gate tooling; D-X.257).
    let label = |s: &RunStep<'_>| s.label.clone();
    let sel = Selection { xtask_cmds: BTreeSet::from(["so".to_string(), "static".to_string()]), ..Selection::default() };
    assert!(!needs_products(repo(), &sel) && builds_products(&root(), repo(), &sel, false), "`so` alone builds the products: {sel:?}");
    let mut steps = vec![products_step(&root(), "cargo", true)];
    // D-X.191: beside other steps the products build runs in its own view, where a read outside the key fails it.
    let env = |s: &RunStep<'_>| s.cmd.get_envs().map(|(k, v)| (k.to_owned(), v.map(|v| v.to_owned()))).collect::<Vec<_>>();
    assert_eq!(env(&steps[0]), [(crate::so_cache::READS_ENV.into(), Some(crate::so_cache::READS_KEY.into()))]);
    assert_eq!(env(&products_step(&root(), "cargo", false)), [], "alone: the plain build");
    let (cmds, tail) = command_steps(&sel.xtask_cmds, "cargo", true);
    steps.extend(cmds);
    let mut conf = sh_step("conformance (1 programs)", "true");
    conf.products = ProductsUse::Reads;
    steps.push(conf);
    steps.push(sh_step("beside", "true"));
    let mut second = sh_step("second writer", "true");
    second.products = ProductsUse::Writes;
    steps.push(second);
    wire_products(&mut steps);
    assert!(tail.is_empty(), "{tail:?}");
    assert_eq!(steps.iter().map(label).collect::<Vec<_>>(), ["products (cargo xtask so)", "cargo xtask static", "conformance (1 programs)", "beside", "second writer"]);
    let after: Vec<Vec<usize>> = steps.iter().map(|s| s.after.clone()).collect();
    assert_eq!(after, [vec![], vec![0, 4], vec![0, 4], vec![], vec![0]], "readers after every writer, writers in turn");
    // A tail command may write the products: `static` joins the tail, after `layout-check` as before.
    let sel = BTreeSet::from(["so".to_string(), "static".to_string(), LAYOUT_CHECK.to_string(), "fuzz-check".to_string()]);
    let (cmds, tail) = command_steps(&sel, "cargo", true);
    assert_eq!(cmds.iter().map(|s| (label(s), s.products)).collect::<Vec<_>>(), [("cargo xtask fuzz-check".to_string(), ProductsUse::None)]);
    assert_eq!(tail, [LAYOUT_CHECK, "static"]);
}

// AFFECTED-LAYOUT-ROWS-2: two steps that run test-group binaries never run at once (a nextest group orders its
// tests within one run only), while a step outside the groups runs beside them.
#[test]
fn two_test_group_steps_never_run_at_once() {
    // Trace: no spec clause (gate tooling; AFFECTED-LAYOUT-ROWS-2).
    let root = std::env::temp_dir().join(format!("xtask-groups-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("target")).unwrap();
    let log = root.join("target").join("affected.log");
    let mut g1 = sh_step("g1", &format!("touch g1.started; {}; touch g1.ended", wait_for("n", 9)));
    g1.group = true;
    // Were it started beside g1, it would see g1 started and not ended.
    let mut g2 = sh_step("g2", &format!("{}; [ -f g1.ended ] || exit 8", wait_for("g1.started", 9)));
    g2.group = true;
    let n = sh_step("n", &format!("touch n; {}", wait_for("g1.started", 9)));
    let got = run_steps(&root, &log, vec![g1, g2, n], 3, 4);
    assert!(got.iter().all(|(_, o, _)| *o == Outcome::Ok), "{got:?} {}", fs::read_to_string(&log).unwrap_or_default());
    let _ = fs::remove_dir_all(&root);
}

// GATE-CI-OVERLAP: a step that runs only after steps that ended ok is not run when one of them failed, one at a time
// or side by side: the run fails, the failed step keeps the only FAIL line, and a step that needs nothing still runs.
#[test]
fn a_step_needing_a_failed_step_is_not_run() {
    // Trace: no spec clause (gate tooling; GATE-CI-OVERLAP).
    let root = std::env::temp_dir().join(format!("xtask-needs-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("target")).unwrap();
    let log = root.join("target").join("affected.log");
    for slots in [1, 2] {
        let mut needs = sh_step("needs", "echo out-needs");
        needs.after.push(0);
        needs.needs_ok = true;
        let mut after_only = sh_step("after-only", "echo out-after-only");
        after_only.after.push(0);
        let steps = vec![sh_step("bad", "exit 3"), needs, after_only, sh_step("free", "echo out-free")];
        let got: Vec<Outcome> = run_steps(&root, &log, steps, slots, 4).into_iter().map(|(_, o, _)| o).collect();
        assert_eq!(got, [Outcome::Failed, Outcome::Failed, Outcome::Ok, Outcome::Ok], "{slots} slot(s)");
        let text = fs::read_to_string(&log).unwrap();
        assert!(!text.contains("out-needs") && text.contains("out-after-only") && text.contains("out-free"), "{slots}: {text:?}");
        assert!(text.contains("STEP FAILED: bad") && !text.contains("STEP FAILED: needs"), "{slots}: {text:?}");
        assert!(text.contains("== needs\nnot run: it needs `bad`, which failed\n== after-only"), "{slots}: {text:?}");
        let _ = fs::remove_file(&log);
    }
    let _ = fs::remove_dir_all(&root);
}

// GATE-CI-OVERLAP: the escalated FULL run's plan runs every check the serial gate ran (clippy, each of `cargo xtask
// test`'s steps, the cheap steps when asked, each validation self-test), each once; the first pass waits for the
// products and the test build, every other step that runs or reads products (the validation self-tests too) for the
// products, the native pass for the test build too. Only the steps that run no test (clippy, status, the validation
// self-tests) are niced beside others; a step that runs tests runs at the gate's priority (tests set and read their
// own), and one step at a time nothing is niced. A niced and a direct step of the plan
// run the given program with their arguments (`nice` runs that program, not itself), and the program the gate
// gives, this binary, runs under `nice`.
#[test]
fn the_full_plan_runs_every_gate_step_once_after_what_it_needs() {
    // Trace: no spec clause (gate tooling; GATE-CI-OVERLAP).
    let args = |s: &RunStep<'_>| s.cmd.get_args().map(|a| a.to_string_lossy().into_owned()).collect::<Vec<_>>();
    let name = |s: &RunStep<'_>| args(s).last().cloned().unwrap_or_default();
    let exe = Path::new("/bin/echo");
    let root = std::env::temp_dir().join(format!("xtask-full-plan-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("target")).unwrap();
    let log = root.join("target").join("affected.log");
    let ran: Vec<RunStep<'_>> = full_plan(exe, false, false, true).into_iter().filter(|s| ["status", "products"].contains(&name(s).as_str())).collect();
    assert_eq!(ran.iter().map(|s| s.cmd.get_program() == "nice").collect::<Vec<_>>(), [false, true]);
    let got: Vec<Outcome> = run_steps(&root, &log, ran, 2, 4).into_iter().map(|(_, o, _)| o).collect();
    let text = fs::read_to_string(&log).unwrap();
    assert_eq!(got, [Outcome::Ok, Outcome::Ok], "planned steps did not run: {text}");
    for n in ["products", "status"] {
        assert!(log_section(&text, &format!("cargo xtask test-step {n}")).contains(&format!("test-step {n}\n")), "{n} did not run the plan's program: {text}");
    }
    let _ = fs::remove_dir_all(&root);
    // The gate's program, this binary, runs under `nice` too (here the test binary: `--list` runs no test).
    let out = Command::new("nice").args(["-n".as_ref(), "19".as_ref(), own_image().as_os_str(), "--list".as_ref()]).output().unwrap();
    let listed = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success() && listed.contains("the_full_plan_runs_every_gate_step_once_after_what_it_needs"), "{out:?}");
    for (cheap, long, beside) in [(false, false, true), (true, true, true), (false, false, false)] {
        let plan = full_plan(exe, cheap, long, beside);
        let mut got: Vec<String> = plan.iter().map(name).collect();
        let mut want: Vec<String> = crate::GATE_STEPS.iter().chain(crate::PLAN_STEPS).chain(VALIDATION_SELF_TESTS).map(|s| s.to_string()).collect();
        want.retain(|s| (long || s != "long-sweeps") && (cheap || s != "cheap"));
        got.sort();
        want.sort();
        assert_eq!(got, want, "cheap {cheap} long {long}");
        let at = |n: &str| plan.iter().position(|s| name(s) == n).unwrap();
        let (products, build) = (at("products"), at("tests-build"));
        let base: Vec<usize> = if cheap { vec![at("cheap")] } else { Vec::new() };
        for (i, s) in plan.iter().enumerate() {
            let n = name(s);
            let mut want_after = base.clone();
            match n.as_str() {
                "cheap" => want_after.clear(),
                "tests" | "tests-native" => want_after.extend([products, build]),
                "products" | "tests-build" | "clippy-workspace" | "status" => {}
                _ => want_after.push(products),
            }
            assert_eq!(s.after, want_after, "{n}");
            assert!(s.needs_ok && s.after.iter().all(|&d| d < i), "{n}");
            // The steps that run no test, named here, not read from the list the plan reads.
            let untested = ["clippy-workspace", "status"].contains(&n.as_str()) || VALIDATION_SELF_TESTS.contains(&n.as_str());
            assert_eq!(s.cmd.get_program() == "nice", beside && untested, "{n}: {:?}", args(s));
            assert_eq!(crate::low_priority_step(&n), untested, "{n}: the gate step's own check");
            let direct = s.cmd.get_program() == exe && args(s) == ["test-step", n.as_str()];
            assert!(args(s) == ["-n", "19", "/bin/echo", "test-step", n.as_str()] || (!beside || !untested) && direct, "{n}");
        }
    }
    let text = "== a\nx\n== clippy --workspace\nerr 1\n  ctx\nSTEP FAILED: clippy --workspace\n== b\ny\n";
    assert_eq!(log_section(text, CLIPPY_LABEL), "err 1\n  ctx\nSTEP FAILED: clippy --workspace\n");
    assert_eq!(log_section(text, "missing"), "");
}

// A gate step that runs tests checks, before anything else, that it runs under its gate's priority and cgroup, so a
// plan that nices it fails at once with the step named, not in the tests that read those. CPU affinity is not
// compared: the host may re-pin a running gate's processes one at a time, and a step started meanwhile must still run
// (D-X.267). Here through `cargo xtask test-step`'s entry, in a child of this test: started directly or under
// `taskset` on one CPU the check passes (the unknown step is then the error); under `nice -n 19` it names the nice.
#[test]
fn a_step_that_runs_tests_refuses_conditions_other_than_its_gates() {
    // Trace: no spec clause (gate tooling).
    const CHILD: &str = "XTASK_TEST_STEP_CONDITIONS_CHILD";
    if let Some(want) = std::env::var_os(CHILD) {
        let e = crate::test_step(&root(), &["no-such-step".to_string()]).expect_err("an unknown step");
        assert!(e.contains(&*want.to_string_lossy()), "{e}");
        println!("child checked");
        return;
    }
    let row = |k: &'static str, v: &str| (k, v.to_string());
    let gate = [row("nice", "0"), row("scheduling policy", "0"), row("cgroup", "0::/g")];
    assert_eq!(conditions_differ("tests", &gate, &gate), Ok(()));
    let e = conditions_differ("tests", &[row("nice", "19"), row("scheduling policy", "0"), row("cgroup", "0::/h")], &gate).unwrap_err();
    assert!(e.contains("step tests ") && e.contains("nice 19 (the gate's 0)") && e.contains("cgroup 0::/h (the gate's 0::/g)") && !e.contains("policy"), "{e}");
    let own = process_conditions(std::process::id()).unwrap();
    let me = format!("{}::a_step_that_runs_tests_refuses_conditions_other_than_its_gates", module_path!().split_once("::").map_or("", |(_, p)| p));
    // `how`: the wrapper and its arguments before this binary, if any.
    let run = |how: &[&str], want: &str| {
        let mut c = Command::new(how.first().map_or(own_image(), PathBuf::from));
        if !how.is_empty() {
            c.args(&how[1..]).arg(own_image());
        }
        let o = c.args([me.as_str(), "--exact", "--nocapture"]).env(CHILD, want).output().unwrap();
        let out = String::from_utf8_lossy(&o.stdout);
        assert!(o.status.success() && out.contains("child checked") && out.contains("1 passed"), "under {how:?}: {o:?}");
    };
    let usage = "usage: cargo xtask test-step <step>";
    run(&[], usage);
    let status = read(Path::new("/proc/self/status"));
    let cpus = status.lines().find_map(|l| l.strip_prefix("Cpus_allowed_list:")).unwrap().trim().to_string();
    let first = cpus.split([',', '-']).next().unwrap().to_string();
    if first == cpus {
        println!("skip the child on fewer CPUs: this test may use only CPU {cpus}, so no smaller set exists");
    } else {
        run(&["taskset", "-c", &first], usage);
    }
    let nice = own[0].1.clone();
    if nice == "19" {
        println!("skip the niced child: this test runs at nice 19 already, so `nice -n 19` changes nothing");
    } else {
        run(&["nice", "-n", "19"], &format!("step no-such-step runs libniji's tests or processes under other conditions than its gate: nice 19 (the gate's {nice})"));
    }
    let keys: Vec<&str> = own.iter().map(|(k, _)| *k).collect();
    assert_eq!(keys, ["nice", "real-time priority", "scheduling policy", "cgroup"]);
    assert!(own.iter().all(|(_, v)| !v.is_empty()), "{own:?}");
}

// AFFECTED-LAYOUT-ROWS-2: the binaries of the nextest test groups are read from the grouped overrides; any other
// form of a grouped filter (a test name, a pattern) gives none, so no test step runs beside another; a unit-test
// binary is the crate's name with `_`. PRODUCTS-AREA-BINARIES leg 3: a whole area binary is grouped as
// `binary_id(<package>::<area>)`, and each of its modules is then in the group.
#[test]
fn the_test_group_binaries_come_from_the_grouped_overrides_or_none() {
    // Trace: no spec clause (gate tooling; AFFECTED-LAYOUT-ROWS-2).
    let live = test_group_binaries(&read(&root().join(".config/nextest.toml"))).expect("the live grouped filters are binary names");
    let pkg = crate::products_area::PACKAGE;
    assert!(live.contains(&format!("{pkg}::system")) && !live.contains("aio_products"), "{live:?}");
    let grouped = |c: &str, t: &str| in_test_group(Some(&live), c, false, &[t]);
    assert!(grouped(pkg, "dns_products") && grouped(pkg, "admin_products") && !grouped(pkg, "aio_products") && !grouped(pkg, "getopt_products"), "{live:?}");
    // The FULL run's first pass runs beside the native and interposed passes, and a group orders its tests within one
    // nextest run only: those passes run no grouped binary. The native pass runs a products area binary only for its
    // `PASS2_PRODUCTS` modules.
    for g in &live {
        assert!(g.split_once("::").is_some_and(|(p, _)| p == pkg), "{g}: a grouped binary outside the products area binaries also runs in the native pass, beside the first");
    }
    for (k, t) in crate::nextest::PASS2_PRODUCTS {
        assert!(!grouped(k, t), "{k}::{t} runs in the native pass, beside the first pass's grouped tests");
    }
    for run in crate::nextest::interposed_runs(&root()).unwrap() {
        let ts: Vec<&str> = run.windows(2).filter(|w| w[0] == "--test").map(|w| w[1].as_str()).collect();
        assert!(run.len() > 1 && !in_test_group(Some(&live), &run[1], run.contains(&"--lib".to_string()), &ts), "{run:?}");
    }
    let cfg = |filter: &str| format!("[test-groups]\nonly = {{ max-threads = 1 }}\n[[profile.default.overrides]]\n# a filter here\nfilter = {filter}\ntest-group = \"only\"\n[[profile.default.overrides]]\nfilter = \"test(/^x/)\"\npriority = 1\n");
    assert_eq!(test_group_binaries(&cfg("\"binary(=a_b) | binary(=c-d)\"")), Some(["a_b", "c-d"].map(String::from).into()));
    assert_eq!(test_group_binaries(&cfg("\"\"\"\nbinary(=a)\n| binary(=b)\n\"\"\"")), Some(["a", "b"].map(String::from).into()));
    assert_eq!(test_group_binaries(&cfg("\"binary_id(p-q::a) | binary(=b)\"")), Some(["p-q::a", "b"].map(String::from).into()));
    assert_eq!(test_group_binaries(&cfg("\"binary(=a) | test(=t)\"")), None);
    assert_eq!(test_group_binaries(&cfg("\"binary(~a)\"")), None);
    assert_eq!(test_group_binaries(&cfg("\"binary_id(a)\"")), None, "a binary id names its package");
    assert_eq!(test_group_binaries(&cfg("\"binary(=p::a)\"")), None, "a binary name has no package");
    assert_eq!(test_group_binaries(&cfg("\"binary_id(p::a) & test(/^m::/)\"")), None);
    let g: BTreeSet<String> = ["niji_boundary", "dns_products"].map(String::from).into();
    assert!(in_test_group(Some(&g), "niji-boundary", true, &[]) && !in_test_group(Some(&g), "niji-boundary", false, &["x"]));
    assert!(in_test_group(Some(&g), "niji", false, &["x", "dns_products"]) && !in_test_group(Some(&g), "niji", true, &["x"]));
    assert!(in_test_group(None, "niji", false, &["x"]));
}

// AFFECTED-LAYOUT-ROWS-2: a crate's first pass splits into what runs no products (beside the products build) and
// what may (after it): a products target, a target the repository does not know, unit tests whose sources name
// the products or of a crate it does not know.
#[test]
fn the_first_pass_splits_at_what_runs_the_products() {
    // Trace: no spec clause (gate tooling; AFFECTED-LAYOUT-ROWS-2).
    let r = root();
    let mut repo = Repo::load(&r);
    for (name, products) in [("pure_fixture", false), ("products_fixture", true)] {
        repo.targets.push(Target { krate: "niji-math".into(), name: name.into(), sections: BTreeSet::new(), refs: BTreeSet::new(), support: BTreeSet::new(), products, text: String::new(), own: 0, uses: None, idents: Default::default() });
    }
    let (early, early_lib, late, late_lib) = first_pass_split(&repo, &r, "niji-math", &["pure_fixture", "products_fixture", "elem_products", "no_such_target"], true);
    assert_eq!((early, early_lib, late, late_lib), (vec!["pure_fixture"], true, vec!["products_fixture", "elem_products", "no_such_target"], false));
    assert_eq!(first_pass_split(&repo, &r, "niji-math", &[], false), (vec![], false, vec![], false));
    assert_eq!(first_pass_split(&repo, &r, "no-such-crate", &[], true), (vec![], false, vec![], true));
}

// AFFECTED-LAYOUT-ROWS-2: beside other steps a test step gets its share of the CPUs' test threads; alone, nothing
// is set; a count the caller set is kept.
#[test]
fn a_test_step_beside_others_gets_its_share_of_the_test_threads() {
    // Trace: no spec clause (gate tooling; AFFECTED-LAYOUT-ROWS-2).
    let env = |c: &Command, k: &str| c.get_envs().find(|(n, _)| *n == k).and_then(|(_, v)| v).map(|v| v.to_string_lossy().into_owned());
    let mut alone = Command::new("true");
    share_test_threads(&mut alone, 48, 1);
    assert_eq!(alone.get_envs().count(), 0);
    let mut beside = Command::new("true");
    share_test_threads(&mut beside, 48, 4);
    for (var, n) in [("NEXTEST_TEST_THREADS", crate::nextest::test_threads(12)), ("RUST_TEST_THREADS", 12)] {
        let want = if std::env::var_os(var).is_some() { None } else { Some(n.to_string()) };
        assert_eq!(env(&beside, var), want, "{var}");
    }
    let mut tiny = Command::new("true");
    share_test_threads(&mut tiny, 2, 4);
    if std::env::var_os("RUST_TEST_THREADS").is_none() {
        assert_eq!(env(&tiny, "RUST_TEST_THREADS").as_deref(), Some("1"));
    }
}

// The xtask tests that run products (`transcripts` runs `target/niji/ldconfig`) come after the products build;
// the unit tests and every other xtask target go beside it; every target is in exactly one of the two commands
// (cargo's rule: `tests/*.rs` and `tests/*/main.rs`, nothing else), so none is dropped.
#[test]
fn the_xtask_targets_that_run_products_wait_for_the_products() {
    // Trace: no spec clause (gate tooling; GATE-BOUNDED-PARALLEL).
    let named = |v: &[String]| v.windows(2).filter(|w| w[0] == "--test").map(|w| w[1].clone()).collect::<Vec<_>>();
    let fx = std::env::temp_dir().join(format!("xtask-split-{}", std::process::id()));
    let _ = fs::remove_dir_all(&fx);
    let t = fx.join("xtask").join("tests");
    for d in ["dir_plain", "dir_products", "fixtures/sub"] {
        fs::create_dir_all(t.join(d)).unwrap();
    }
    for (f, text) in [("plain.rs", "fn main() {}"), ("runs.rs", "let p = root.join(\"target/niji/ldconfig\");"), ("notes.txt", "target/niji"), ("dir_plain/main.rs", "mod helper;"), ("dir_plain/helper.rs", ""), ("dir_products/main.rs", "mod helper;"), ("dir_products/helper.rs", "target/niji-test/iconv"), ("fixtures/sub/x.rs", "")] {
        fs::write(t.join(f), text).unwrap();
    }
    let (beside, after, units) = xtask_test_split(&fx);
    assert_eq!(beside, ["test", "-p", "xtask", "--bins", "--test", "dir_plain", "--test", "plain"], "no unit test reads products: no filter");
    assert!(units.is_empty(), "{units:?}");
    assert_eq!(after[..3], ["test", "-p", "xtask"], "{after:?}");
    assert_eq!((named(&beside), named(&after)), (vec!["dir_plain".to_string(), "plain".into()], vec!["dir_products".to_string(), "runs".into()]));
    // AFFECTED-LAYOUT-ROWS-2: unit tests that read products (`reads_live`, and `later` through the helper after
    // the file's last test) are skipped beside the build and run after it by the same names; `plain` names one of
    // them, so it runs unfiltered after the build too. A test that only writes text naming a product stays.
    let s = fx.join("xtask").join("src");
    fs::create_dir_all(s.join("sub")).unwrap();
    let unit = "#[test]\nfn reads_live() {\n    let real = root.join(\"target/niji\");\n}\n#[test]\nfn unrelated() {\n    let x = \"target/niji\";\n}\n";
    fs::write(s.join("a.rs"), unit).unwrap();
    fs::write(s.join("sub").join("b.rs"), "#[test]\nfn later() {\n    helper();\n}\nfn helper() {\n    let n = dir.join(\"niji\");\n}\n").unwrap();
    fs::write(t.join("plain.rs"), "fn main() { /* reads_live */ }").unwrap();
    let (beside, after, units) = xtask_test_split(&fx);
    let _ = fs::remove_dir_all(&fx);
    assert_eq!(beside, ["test", "-p", "xtask", "--bins", "--test", "dir_plain", "--", "--skip", "later", "--skip", "reads_live"], "{beside:?}");
    assert_eq!(units, ["test", "-p", "xtask", "--bins", "--", "later", "reads_live"], "{units:?}");
    assert_eq!(named(&after), ["dir_products", "plain", "runs"], "{after:?}");
    // The live tree: `transcripts` (it runs `target/niji/ldconfig`) waits, the other targets go beside; the
    // manifest lint unit test (it reads `target/niji`) runs after the build.
    let (beside, after, units) = xtask_test_split(&root());
    let (b, a) = (named(&beside), named(&after));
    assert!(a.contains(&"transcripts".to_string()) && !b.contains(&"transcripts".to_string()), "{beside:?} {after:?}");
    assert!(["affected_mode", "header_p2_fixed_rows", "probe_client"].iter().all(|n| b.contains(&n.to_string())), "{beside:?} {after:?}");
    let lint = "a_product_build_leaves_no_earlier_product_for_the_manifest_lint".to_string();
    assert!(units.contains(&lint) && beside.windows(2).any(|w| w[0] == "--skip" && w[1] == lint), "{beside:?} {units:?}");
    println!("unit tests run after the products: {:?}", &units[5..]);
}

#[test]
fn xtask_steps_after_the_products_build_say_the_products_are_built() {
    // no spec clause (test-harness tooling; TRANSCRIPTS-SKIP-NO-ICONV, D-X.197): an xtask step that waits for the
    // products build carries the variable that makes a missing product fail the xtask tests; a step that may
    // run beside the build has it removed, also when the gate's own environment holds it.
    let built = crate::nextest::PRODUCTS_BUILT;
    let var = |s: &RunStep<'_>| s.cmd.get_envs().find(|(k, _)| *k == built.0).map(|(_, v)| v.map(|v| v.to_string_lossy().into_owned()));
    let args = ["test".to_string(), "-p".to_string(), "xtask".to_string()];
    let after = xtask_test_step("cargo", "after", &args, true);
    assert_eq!(var(&after), Some(Some(built.1.to_string())), "the step after the products build");
    assert_eq!((after.products, after.tests, after.krate.as_deref()), (ProductsUse::Reads, true, Some("xtask")));
    let beside = xtask_test_step("cargo", "beside", &args, false);
    assert_eq!(var(&beside), Some(None), "a step beside the products build: removed");
    assert_eq!(beside.products, ProductsUse::None);
}

// The memory room is the smallest `memory.max` on the cgroup's path (`max` is no limit); side by side needs
// `SIDE_BY_SIDE_BYTES`, and an unreadable limit runs the steps one after the other.
#[test]
fn side_by_side_needs_the_measured_memory_under_the_smallest_cgroup_limit() {
    // Trace: no spec clause (gate tooling; GATE-BOUNDED-PARALLEL).
    let fs_of = |m: &'static [(&'static str, &'static str)]| move |p: &str| m.iter().find(|(k, _)| *k == p).map(|(_, v)| (*v).to_string());
    let nested = fs_of(&[("/sys/fs/cgroup/a/memory.max", "17179869184\n"), ("/sys/fs/cgroup/a/b/memory.max", "8589934592\n"), ("/sys/fs/cgroup/a/b/c/memory.max", "max\n")]);
    assert_eq!(cgroup_limit("1:name=x:/q\n0::/a/b/c\n", &nested), Some(8 << 30));
    assert_eq!(cgroup_limit("0::/a/b/\n", &nested), Some(8 << 30));
    assert_eq!(cgroup_limit("0::/\n", &nested), None);
    assert_eq!(cgroup_limit("0::a/b\n", &nested), None);
    assert_eq!(cgroup_limit("1:memory:/a\n", &nested), None);
    // AFFECTED-LAYOUT-ROWS-2: steps at a time: memory first (one below the measured pair), then one per
    // STEP_CPUS free CPUs (the run's own, at most the host's free ones; unknown: none free), never fewer than the
    // pair.
    let slots = |room: Option<u64>, cpus: usize, host: Option<usize>| step_slots(room, cpus, host).0;
    assert_eq!(slots(Some(SIDE_BY_SIDE_BYTES), 96, Some(96)), 2);
    assert_eq!(slots(Some(SIDE_BY_SIDE_BYTES - 1), 96, Some(96)), 1);
    assert_eq!(slots(None, 96, Some(96)), 1);
    assert_eq!(slots(Some(16 << 30), 48, Some(47)), 3);
    assert_eq!(slots(Some(16 << 30), 96, Some(96)), 5);
    assert_eq!(slots(Some(16 << 30), 12, Some(12)), 2);
    assert_eq!(slots(Some(16 << 30), 48, Some(0)), 2);
    assert_eq!(slots(Some(16 << 30), 48, None), 2);
    // A run held to 36 CPUs on a host with 43 free: the run's 36 count (3 steps), not 43 or 36 minus the load.
    assert_eq!(slots(Some(16 << 30), 36, Some(43)), 3);
    assert_eq!(slots(Some(16 << 30), 36, Some(30)), 2);
    // The host's free CPUs: online `cpuN` lines (not the `cpu` total) minus the load, rounded up.
    let stat = "cpu  1 2 3\ncpu0 1 2 3\ncpu1 1 2 3\ncpu2 1 2 3\ncpu3 1 2 3\nintr 5\n";
    assert_eq!(host_free_cpus(stat, "0.00 0.1 0.2 1/100 7\n"), Some(4));
    assert_eq!(host_free_cpus(stat, "1.2 0.1 0.2 1/100 7\n"), Some(2));
    assert_eq!(host_free_cpus(stat, "9.0 0.1 0.2 1/100 7\n"), Some(0));
    assert_eq!(host_free_cpus(stat, ""), None);
    assert_eq!(host_free_cpus("intr 5\n", "0.5 0 0 1/1 1\n"), None);
}

/// XTASK-AFFECTED-FAIL-EARLY: an env-gated fixture. It passes unless `NIJI_AFFECTED_FAIL_FIXTURE` is set; with it
/// set, `NIJI_AFFECTED_FAIL_FIXTURE=1 cargo xtask affected --only xtask --run` shows a real failed test step's
/// report (the end-to-end plant in handoff/XTASK-AFFECTED-FAIL-EARLY-plants.txt).
#[test]
fn affected_fail_early_fixture() {
    // Trace: no spec clause (test-harness reporting fixture; XTASK-AFFECTED-FAIL-EARLY).
    if std::env::var_os("NIJI_AFFECTED_FAIL_FIXTURE").is_some() {
        panic!("FIXTURE-PANIC-MARKER: this test fails on purpose because NIJI_AFFECTED_FAIL_FIXTURE is set");
    }
}

/// The output of `cargo test -p niji-x` with one failure in the unit tests and one in `tests/sweep.rs`.
const CARGO_TEST_FAILS: &str = "   Compiling niji-x v0.1.0\n    Finished `test` profile [unoptimized] target(s) in 1.00s\n     Running unittests src/lib.rs (target/debug/deps/niji_x-0123abcd)\n\nrunning 2 tests\ntest a::passes ... ok\ntest a::breaks ... FAILED\n\nfailures:\n\n---- a::breaks stdout ----\n\nthread 'a::breaks' panicked at src/a.rs:9:5:\nassertion `left == right` failed\n  left: 1\n right: 2\nnote: run with `RUST_BACKTRACE=1` environment variable to display a backtrace\n\n\nfailures:\n    a::breaks\n\ntest result: FAILED. 1 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s\n\n     Running tests/sweep.rs (target/debug/deps/sweep-89abcdef)\n\nrunning 1 test\ntest edge ... FAILED\n\nfailures:\n\n---- edge stdout ----\nthread 'edge' panicked at tests/sweep.rs:3:5:\nL1\nL2\nL3\nL4\nL5\n\nfailures:\n    edge\n\ntest result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s\n";

// A failed test step names its failing tests and their panics right under its FAIL line, before the next step's
// line; a passing test step prints its line only; an earlier step's output is not read.
#[test]
fn a_failed_test_step_names_its_failures_under_its_fail_line() {
    // Trace: no spec clause (test-harness reporting; XTASK-AFFECTED-FAIL-EARLY).
    let root = std::env::temp_dir().join(format!("xtask-failearly-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("target")).unwrap();
    let log = root.join("target").join("affected.log");
    fs::write(root.join("fails.txt"), CARGO_TEST_FAILS).unwrap();
    let mut out: Vec<u8> = Vec::new();
    let sh = |script: &str| {
        let mut c = Command::new("sh");
        c.args(["-c", script]);
        c
    };
    assert_eq!(step_out(&root, &log, "test -p niji-w", &mut sh("echo '---- old stdout ----'; echo \"thread 'old' panicked at x\"; exit 0"), Some("niji-w"), &mut out), Outcome::Ok);
    let passing = String::from_utf8(out.clone()).unwrap();
    assert_eq!(passing.lines().count(), 1, "a passing step printed more than its line: {passing:?}");
    assert_eq!(step_out(&root, &log, "test -p niji-x", &mut sh("cat fails.txt; exit 101"), Some("niji-x"), &mut out), Outcome::Failed);
    assert_eq!(step_out(&root, &log, "test -p niji-z", &mut sh("exit 0"), Some("niji-z"), &mut out), Outcome::Ok);
    let got = String::from_utf8(out).unwrap();
    let lines: Vec<&str> = got.lines().map(|l| l.split_once("s  ").map_or(l, |(_, r)| r)).collect();
    let want = [
        "ok    test -p niji-w".to_string(),
        "FAIL  test -p niji-x".to_string(),
        "        failing tests (2):".to_string(),
        "          niji-x a::breaks".to_string(),
        "            | thread 'a::breaks' panicked at src/a.rs:9:5:".to_string(),
        "            | assertion `left == right` failed".to_string(),
        "            |   left: 1".to_string(),
        "            |  right: 2".to_string(),
        "          niji-x::sweep edge".to_string(),
        "            | thread 'edge' panicked at tests/sweep.rs:3:5:".to_string(),
        "            | L1".to_string(),
        "            | L2".to_string(),
        "            | L3".to_string(),
        "            | L4".to_string(),
        format!("        full output: {} (this step from line 4)", log.display()),
        "ok    test -p niji-z".to_string(),
    ];
    assert_eq!(lines, want, "the console was {got:?}");
    // A step a signal stops (XTASK-GATE-HONEST item 2): its FAIL line says tooling, its failing tests are still named,
    // and this run's marker records it, so the marker stays for the next run.
    let marker = root.join("target").join(super::memory::BUILD_MARKER);
    super::memory::distrust_stopped_build(&root, "false", &[]).unwrap();
    let mut out: Vec<u8> = Vec::new();
    assert_eq!(step_out(&root, &log, "test -p niji-v", &mut sh("cat fails.txt; kill -KILL $$"), Some("niji-v"), &mut out), Outcome::Failed);
    let got = String::from_utf8(out).unwrap();
    let lines: Vec<&str> = got.lines().collect();
    assert!(lines[0].contains("FAIL  test -p niji-v: TOOLING, not the change: signal 9 ended it"), "{got:?}");
    assert_eq!(lines[1], "        failing tests (2):", "{got:?}");
    super::memory::end_build(&root);
    assert_eq!(super::memory::marker_read(&fs::read_to_string(&marker).unwrap()).1, "stopped steps: test -p niji-v");
    let _ = fs::remove_dir_all(&root);
}

// nextest's format: status and output header lines name the binary id and test, `xtask nextest` adds a `---- `
// line per failure. At most 10 tests are shown (with the count of the rest), long lines are cut, a failure
// without a panic says so, a panic under another test's line is not attributed, and a step naming no failing
// test shows its first error lines.
#[test]
fn the_failed_test_report_reads_nextest_output_and_stays_bounded() {
    // Trace: no spec clause (test-harness reporting; XTASK-AFFECTED-FAIL-EARLY).
    let mut own = String::from("== test -p niji-y\n    Starting 14 tests across 1 binary\n        SIGSEGV [   0.010s] (  1/14) niji-y::t crash\n");
    own.push_str("        PASS [   0.001s] (  2/14) niji-y::t fine\nthread 'fine' panicked at tests/t.rs:1:1:\nnot this one\n");
    // nextest 0.9.1xx (as on the build hosts, 11-06): indented output under `stdout ───` / `stderr ───`; case_1
    // has the older `──── STDERR: <binary id> <test>` header, which names the test.
    for i in 0..12 {
        let (out_h, err_h, ind) = if i == 1 { (format!("──── STDOUT:             niji-y::t case_{i}"), format!("──── STDERR:             niji-y::t case_{i}"), "") } else { ("  stdout ───".to_string(), "  stderr ───".to_string(), "    ") };
        own.push_str(&format!("        FAIL [   0.010s] ({:>3}/14) niji-y::t case_{i}\n{out_h}\n\n{ind}running 1 test\n{ind}test case_{i} ... FAILED\n\n{ind}failures:\n\n{ind}failures:\n{ind}    case_{i}\n\n{ind}test result: FAILED. 0 passed; 1 failed\n\n", i + 3));
        own.push_str(&format!("{err_h}\n\n{ind}thread 'case_{i}' (12{i}) panicked at tests/t.rs:{i}:1:\n{ind}boom {i}{}\n{ind}note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace\n\n", if i == 0 { "x".repeat(400) } else { String::new() }));
    }
    own.push_str("     Summary [   0.200s] 14 tests run: 1 passed, 13 failed\n---- niji-y::t crash stdout ----\n");
    for i in 0..12 {
        own.push_str(&format!("---- niji-y::t case_{i} stdout ----\n"));
    }
    let r = failed_tests_report(&own, "niji-y", Path::new("/x/affected.log"), 7);
    for want in [
        "        failing tests (13):\n          niji-y::t crash\n            (no panic message in the output; see the log)\n          niji-y::t case_0\n            | thread 'case_0' (120) panicked at tests/t.rs:0:1:\n            | boom 0xxx",
        "xxx [line cut]\n          niji-y::t case_1\n            | thread 'case_1' (121) panicked at tests/t.rs:1:1:\n            | boom 1\n          niji-y::t case_2\n",
        "          niji-y::t case_8\n            | thread 'case_8' (128) panicked at tests/t.rs:8:1:\n            | boom 8\n          ... and 3 more failing tests",
        "        full output: /x/affected.log (this step from line 7)\n",
    ] {
        assert!(r.contains(want), "missing {want:?} in {r}");
    }
    assert!(!r.contains("case_9\n") && !r.contains("'fine'") && !r.contains("not this one"), "{r}");
    assert!(r.lines().all(|l| l.chars().count() <= EARLY_WIDTH + 30), "a line was not cut: {r}");
    let build = failed_tests_report("== test -p niji-y\nerror[E0425]: cannot find value `x` in this scope\n  --> tests/t.rs:1:1\n", "niji-y", Path::new("/x/affected.log"), 1);
    assert_eq!(build, "        no failing test named in the step's output (a build error, or a runner that did not finish)\n          error[E0425]: cannot find value `x` in this scope\n        full output: /x/affected.log (this step from line 1)\n");
}

/// A temporary root whose `conformance/run.sh` stands in for the real runner, printing its message formats:
/// `good` passes; `bad` exits with status 134 (SIGABRT) and a missing stderr text, 5 stdout and 50 stderr lines
/// (the last one far wider than the cut); `nobuild` does not build and has an earlier run's stdout and stderr.
fn fake_conformance_root(tag: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("xtask-conf-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("conformance").join("build")).unwrap();
    fs::create_dir_all(root.join("target")).unwrap();
    let script = r#"b=conformance/build; fail=0; pass=0
for n in "$@"; do
  case $n in
  good) pass=$((pass + 1)) ;;
  bad) i=1; while [ $i -le 5 ]; do echo "out-$i"; i=$((i + 1)); done > $b/bad.log.stdout
   i=1; while [ $i -le 49 ]; do echo "err-$i"; i=$((i + 1)); done > $b/bad.log.stderr
   printf 'FAIL: strlen returned 3 %0500d\n' 7 >> $b/bad.log.stderr
   echo "conformance: bad: status 134, expected 0"; echo "conformance: bad: stderr lacks: wanted text"
   echo "conformance: FAIL bad (stderr: conformance/build/bad.log.stderr)"; fail=$((fail + 1)) ;;
  nobuild) echo STALE-STDOUT > $b/nobuild.log.stdout; echo STALE-STDERR > $b/nobuild.log.stderr
   echo "x.c:1: error: boom" > $b/nobuild.log
   echo "conformance: FAIL nobuild (does not build; see conformance/build/nobuild.log)"; fail=$((fail + 1)) ;;
  lhbad) echo STALE-LH-OUT > $b/lhbad.log.stdout; echo STALE-LH-ERR > $b/lhbad.log.stderr
   echo "lh-out" > $b/lhbad.lh.log.stdout; echo "lh-err" > $b/lhbad.lh.log.stderr
   echo "conformance: FAIL lhbad (stderr: conformance/build/lhbad.lh.log.stderr)"; fail=$((fail + 1)) ;;
  lhnobuild) echo "STALE-LH-BUILD" > $b/lhnobuild.log; echo "lh.c:1: error: lh boom" > $b/lhnobuild.lh.log
   echo "conformance: FAIL lhnobuild (does not build against libniji; see conformance/build/lhnobuild.lh.log)"; fail=$((fail + 1)) ;;
  dyn) echo STALE-DYN-OUT > $b/dyn.log.stdout; echo STALE-DYN-ERR > $b/dyn.log.stderr
   echo "dyn-ref-out" > $b/dyn.log.ref.stdout; echo "dyn-niji-out" > $b/dyn.log.niji.stdout
   echo "dyn-niji-err" > $b/dyn.log.niji.stderr
   echo "conformance: dyn (libniji): status 139, expected 0"; echo "conformance: dyn (libniji): stderr lacks: dyn text"
   echo "conformance: FAIL dyn on libniji (stderr: conformance/build/dyn.log.niji.stderr)"; fail=$((fail + 1)) ;;
  esac
done
echo "conformance: $pass passed, $fail failed"; [ $fail -eq 0 ]
"#;
    fs::write(root.join("conformance").join("run.sh"), script).unwrap();
    root
}

// Trace: no spec clause (test-harness reporting, D-X.27): a failed conformance program's name, its end (signal by
// name, the missing stderr text) and the bounded tails of its stdout and stderr reach the report `affected` prints;
// a program that did not build shows its build log, not an earlier run's output; a passing program adds nothing.
#[test]
fn a_failed_conformance_program_reports_its_end_and_output_tails() {
    let root = fake_conformance_root("fail");
    let log = root.join("target").join("affected.log");
    assert!(step(&root, &log, "earlier step", Command::new("sh").args(["-c", "echo 'conformance: FAIL earlier (stderr: x)'"])));
    let (ok, report) = run_conformance(&root, &log, &["good", "bad", "nobuild"]);
    assert!(!ok, "{report}");
    for want in [
        "conformance FAILED: bad: killed by signal 6 SIGABRT (status 134), expected 0; stderr lacks: wanted text\n",
        "  stdout (5 lines):\n    | out-1\n",
        "    | out-5\n",
        "  stderr: last 40 of 50 lines (10 cut; whole file ",
        "    | err-11\n",
        "    | FAIL: strlen returned 3 000",
        " ... (224 more characters cut)\n",
        "conformance FAILED: nobuild: does not build; see conformance/build/nobuild.log\n  build log (1 lines):\n    | x.c:1: error: boom\n",
    ] {
        assert!(report.contains(want), "missing {want:?} in:\n{report}");
    }
    for not in ["| err-10\n", "STALE-", "good", "earlier"] {
        assert!(!report.contains(not), "unexpected {not:?} in:\n{report}");
    }
    let (ok, report) = run_conformance(&root, &log, &["good"]);
    assert!(ok && report.is_empty(), "a passing program printed: {report:?}");
    let _ = fs::remove_dir_all(&root);
}

// Trace: no spec clause (test-harness reporting, D-X.27): under --niji-headers run.sh writes `<name>.lh.log*` and
// names those files in its FAIL lines; the report shows them, not a default-mode run's files of the same program.
#[test]
fn a_failed_niji_headers_conformance_program_reports_its_own_files() {
    let root = fake_conformance_root("lh");
    let log = root.join("target").join("affected.log");
    let (ok, report) = run_conformance(&root, &log, &["good", "lhbad", "lhnobuild"]);
    assert!(!ok, "{report}");
    for want in [
        "  stdout (1 lines):\n    | lh-out\n  stderr (1 lines):\n    | lh-err\n",
        "conformance FAILED: lhnobuild: does not build against libniji; see conformance/build/lhnobuild.lh.log\n  build log (1 lines):\n    | lh.c:1: error: lh boom\n",
    ] {
        assert!(report.contains(want), "missing {want:?} in:\n{report}");
    }
    assert!(!report.contains("STALE-"), "a default-mode file was shown:\n{report}");
    let _ = fs::remove_dir_all(&root);
}

// Trace: no spec clause (test-harness reporting, D-X.27, CONF-DYN-HELPERS): a dynamic-link program failing on libniji
// reports libniji's end with the run named and the tails of libniji's own stdout and stderr, not the reference's run
// or the static-mode files of an earlier build.
#[test]
fn a_failed_dynamic_link_conformance_program_reports_the_failing_run() {
    let root = fake_conformance_root("dyn");
    let log = root.join("target").join("affected.log");
    let (ok, report) = run_conformance(&root, &log, &["good", "dyn"]);
    assert!(!ok, "{report}");
    let want = "conformance FAILED: dyn: libniji: killed by signal 11 SIGSEGV (status 139), expected 0; libniji: stderr lacks: dyn text\n  stdout (1 lines):\n    | dyn-niji-out\n  stderr (1 lines):\n    | dyn-niji-err\n";
    assert!(report.contains(want), "missing {want:?} in:\n{report}");
    for not in ["STALE-", "dyn-ref-out", "good"] {
        assert!(!report.contains(not), "unexpected {not:?} in:\n{report}");
    }
    let _ = fs::remove_dir_all(&root);
}

// Trace: no spec clause (test-harness reporting, D-X.27): a failed step naming no program still shows how it ended.
#[test]
fn a_conformance_step_failing_without_a_program_shows_its_end() {
    let report = conformance_failures(Path::new("/nonexistent"), "== conformance (1 programs)\nrun.sh: 3: cc: not found\n");
    assert!(report.contains("named no failed program") && report.contains("    | run.sh: 3: cc: not found\n"), "{report}");
    assert_eq!(describe_status("status 3, expected 0"), "exit status 3, expected 0");
    assert_eq!(describe_status("status 139, expected signal 6"), "killed by signal 11 SIGSEGV (status 139), expected signal 6");
    assert_eq!(describe_status("stderr lacks: x"), "stderr lacks: x");
}

// Trace: no spec clause (D-X.27): the report reads `run.sh`'s own lines and files; this fails when their format moves.
#[test]
fn the_conformance_report_matches_the_runner_formats() {
    let run = fs::read_to_string(root().join("conformance").join("run.sh")).unwrap();
    for want in [
        // The FAIL lines print `${log#"$root/"}`: `conformance/build/<name>.log` (or `<name>.lh.log` under
        // --niji-headers), the paths conformance_failures takes the file names from.
        r#"root=$(cd "$here/.." && pwd)"#,
        r#"log="$here/build/$name.log""#,
        r#"[ -z "$lh" ] || log="$here/build/$name.lh.log""#,
        r#"2>"$log.stderr" >"$log.stdout""#,
        r#"echo "conformance: $1: status $rc, expected $want_exit""#,
        r#"echo "conformance: $1: stderr lacks: $text""#,
        r#"verdict "$name" "$log.stderr""#,
        r#"echo "conformance: FAIL $name (stderr: ${log#"$root/"}.stderr)""#,
        r#"echo "conformance: FAIL $name (does not build; see ${log#"$root/"})""#,
        r#"echo "conformance: FAIL $name ($hbad; see ${log#"$root/"})""#,
        r#"run_dyn "$exe" "$hdir" ref"#,
        r#"verdict "$name (reference)" "$log.ref.stderr""#,
        r#"echo "conformance: FAIL $name on the reference (stderr: ${log#"$root/"}.ref.stderr)""#,
        r#"run_dyn "$exe-niji" "$ldir" niji"#,
        r#"verdict "$name (libniji)" "$log.niji.stderr""#,
        r#"echo "conformance: FAIL $name on libniji (stderr: ${log#"$root/"}.niji.stderr)""#,
        r#"2>"$log.$3.stderr" >"$log.$3.stdout""#,
    ] {
        assert!(run.contains(want), "conformance/run.sh no longer has {want:?}: update conformance_failures");
    }
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().map(Path::to_path_buf).unwrap_or_default()
}

fn repo() -> &'static Repo {
    static REPO: std::sync::OnceLock<Repo> = std::sync::OnceLock::new();
    // The sync's `.changed.hdr` (present in a VM tree) must not decide the unit tests: no header diff here.
    REPO.get_or_init(|| Repo { hdr_diff: None, xtask_diff: None, entry_diff: None, ..Repo::load(&root()) })
}

// TOOLS-7 (3): only one-line `niji_*` declarations are mappable; anything structural is not.
#[test]
fn header_symbols_reads_one_line_declarations_only() {
    let head = "diff --git a/csys/include/h.h b/csys/include/h.h\n--- a/csys/include/h.h\n+++ b/csys/include/h.h\n@@ -1,0 +2,3 @@\n";
    let d = |body: &str| format!("diff --git a/other.h b/other.h\n+struct s {{\n{head}{body}");
    assert_eq!(header_symbols(&d("+/* c */\n+void *niji_a(void *d, const void *s, unsigned long n);\n-int niji_b(void);\n"), "csys/include/h.h"), Some(vec!["niji_a".to_string(), "niji_b".to_string()]));
    for bad in ["+struct niji_s {\n", "+#define NIJI_X(a) (a)\n", "+int niji_a(int a,\n", "+typedef int niji_t;\n", "+int not_ours(void);\n", "+static inline int niji_i(void) { return 0; }\n", "+/* only a comment */\n"] {
        assert_eq!(header_symbols(&d(bad), "csys/include/h.h"), None, "{bad:?}");
    }
    assert_eq!(header_symbols(&d("+int niji_a(void);\n"), "csys/include/zzz.h"), None, "other file's lines are not this file's");
}

// no spec clause: HEADERS-ABI-REGEN. A layouts.tsv change runs the abi-gen, headers-gen and stubs checks first,
// in every tier (it still escalates); a table that feeds one generator only selects none.
#[test]
fn layouts_table_selects_the_generator_prechecks() {
    for tier in [Tier::Direct, Tier::Wide, Tier::Full] {
        let s = select_tier(repo(), &["spec/abi/layouts.tsv".to_string()], tier);
        for c in ["abi-gen-check", "headers-gen-check", "stubs"] {
            assert!(s.gen_prechecks.contains(c), "{tier:?}: {c}: {:?}", s.gen_prechecks);
        }
        assert!(!s.no_escalation(), "{tier:?}: still FULL");
    }
    for f in ["docs/plants.md", "crates/core/src/string/strlen.rs", "xtask/src/abi.rs"] {
        let (_, s) = sel(&[f]);
        assert!(s.gen_prechecks.is_empty(), "{f}: {:?}", s.gen_prechecks);
    }
}

// no spec clause: HANDBACK-INLOOP-CHECKS. Every generator's inputs and outputs select its own check (directory
// entries by prefix, the stub files by their name pattern), so the direct tier shows a stale generated file before
// the hand-back; a path that is neither selects none.
#[test]
fn generator_inputs_and_outputs_select_their_checks() {
    let cases: &[(&str, &[&str])] = &[
        ("spec/abi/langinfo.tsv", &["locale-gen-check"]),
        ("spec/abi/prototypes.tsv", &["headers-gen-check", "compat-gen-check", "math-gen-check"]),
        ("spec/abi/native.tsv", &["native-gen-check"]),
        ("headers/stdio.h.in", &["headers-gen-check"]),
        ("libc-include/stdio.h", &["headers-gen-check"]),
        ("crates/abi/src/layout.rs", &["abi-gen-check"]),
        ("spec/unicode/15.1.0/UnicodeData.txt", &["unicode-gen-check"]),
        ("crates/core/src/unicode/tables.rs", &["unicode-gen-check"]),
        ("spec/encoding/whatwg/index-jis0208.txt", &["encodings-gen-check"]),
        ("csys/syscalls.tsv", &["csys-gen-check"]),
        ("csys/src/sys/file.c", &["csys-gen-check"]),
        ("crates/boundary/src/posix/s10_math.tsv", &["math-gen-check"]),
        ("crates/boundary/src/native/mod.rs", &["native-gen-check"]),
        ("csys/src/machine/compat_aliases.S", &["compat-gen-check"]),
        ("glibc-functional-spec.md", &["stubs"]),
        ("crates/core/tests/s07_string_clauses.rs", &["stubs"]),
        ("crates/boundary/tests/s10_math_symbols.rs", &["stubs"]),
    ];
    for (f, want) in cases {
        let got = gen_prechecks_for(f);
        for w in *want {
            assert!(got.contains(w), "{f}: {w} not in {got:?}");
        }
    }
    for f in ["spec/abi.md", "headers.md", "csys/src/sysdeps.c", "crates/core/tests/strlen.rs", "crates/core/tests/sx7_clauses.rs", "crates/core/tests/sub/s07_x_clauses.rs", "crates/boundary/src/nr.rs.bak"] {
        assert!(gen_prechecks_for(f).is_empty(), "{f}: {:?}", gen_prechecks_for(f));
    }
    // Every name is a step main.rs's `cheap_step` knows.
    for (p, checks) in GEN_PRECHECKS {
        for c in *checks {
            assert!(crate::precheck::CHEAP_STEPS.contains(c), "{p}: {c}");
        }
    }
}

// no spec clause: XTASK-UNKNOWN-CMD-FAILS. Every command a selection can run (`cargo xtask <c>`: the tables, and each
// literal `xtask_cmds.insert` of affected's sources) is one main.rs dispatches (`COMMANDS`, read from its arms), so a
// removed or renamed command is red here, not a gate step that never ran; and every precheck name XTASK_TRAIN gives is
// a step `cheap_step` knows.
#[test]
fn gate_commands_are_dispatched_commands() {
    let mut named: Vec<(String, String)> = vec![("LAYOUT_CHECK".into(), LAYOUT_CHECK.into())];
    named.extend(XTASK_AUDITS.iter().flat_map(|(m, cmds)| cmds.iter().map(move |c| (format!("XTASK_AUDITS {m}"), c.to_string()))));
    named.extend(XTASK_TRAIN.iter().flat_map(|r| r.cmds.iter().map(move |c| (format!("XTASK_TRAIN {}", r.module), c.to_string()))));
    named.extend(reach::XTASK_ASM_STEPS.iter().map(|(m, c)| (format!("XTASK_ASM_STEPS {m}"), c.to_string())));
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = vec![dir.join("affected.rs")];
    crate::affected::files_under(&dir.join("affected"), &["rs"], &mut files);
    let mut literals = 0;
    for f in files.iter().filter(|f| !f.ends_with("tests.rs")) {
        let text = fs::read_to_string(f).unwrap();
        const INSERT: &str = "xtask_cmds.insert(";
        for (i, _) in text.match_indices(INSERT) {
            let rest = &text[i + INSERT.len()..];
            let Some(lit) = rest.strip_prefix("format!(\"").or_else(|| rest.strip_prefix('"')) else { continue };
            named.push((f.display().to_string(), lit.split('"').next().unwrap().to_string()));
            literals += 1;
        }
    }
    assert!(literals >= 5, "the scan finds the literal inserts of select.rs and readers.rs ({literals})");
    for (src, c) in &named {
        assert!(crate::is_command(c), "{src}: `cargo xtask {c}` names no command main.rs dispatches (COMMANDS: {:?})", crate::COMMANDS);
    }
    for r in XTASK_TRAIN {
        for c in r.checks {
            assert!(crate::precheck::CHEAP_STEPS.contains(c), "XTASK_TRAIN {}: `{c}` is no precheck step (CHEAP_STEPS)", r.module);
        }
    }
}

// no spec clause: HANDBACK-INLOOP-CHECKS. A selection that escalates to FULL runs every cheap FULL step first,
// `stubs` first; one that does not runs only what its files selected; `--only` runs none.
#[test]
fn escalated_selection_runs_every_cheap_step_first() {
    let mut s = Selection { full: vec!["test".into()], ..Selection::default() };
    assert_eq!(prechecks(&s), crate::precheck::CHEAP_STEPS, "escalated: all, in order");
    s.full.clear();
    assert!(prechecks(&s).is_empty(), "nothing selected");
    s.gen_prechecks = ["stubs".to_string(), "headers-gen-check".to_string()].into();
    assert_eq!(prechecks(&s), ["stubs", "headers-gen-check"], "selected only, in CHEAP_STEPS order");
    s.only = true;
    s.full.push("x".into());
    assert!(prechecks(&s).is_empty(), "--only runs no precheck");
}

// no spec clause (TOOLING-PAPERCUTS, audit item 9): an escalated FULL run runs each cheap step once, as a
// precheck: no second `stubs`, and `cargo xtask test` is told to skip them; a run without those prechecks
// (--only) keeps both, so nothing goes unchecked
#[test]
fn escalated_full_run_does_not_repeat_the_cheap_steps() {
    let mut s = Selection { full: vec!["test".into()], ..Selection::default() };
    assert_eq!(full_steps(&s), (false, vec!["cargo", "xtask", "test", crate::precheck::CHEAP_DONE]));
    s.only = true;
    assert_eq!(full_steps(&s), (true, vec!["cargo", "xtask", "test"]));
}

// no spec clause: HEADERS-ABI-REGEN. The prechecks really run the generators' checks: green on this (consistent)
// tree, red on a tree whose tables are missing; the red ones are named.
#[test]
fn generator_prechecks_run_the_checks() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().expect("workspace root");
    let empty = std::env::temp_dir().join(format!("xtask-gen-precheck-{}", std::process::id()));
    fs::create_dir_all(&empty).unwrap();
    let log = empty.join("affected.log");
    let mut s = Selection::default();
    assert!(run_gen_prechecks(&empty, &log, &s).is_empty(), "no precheck selected: nothing to fail");
    for c in ["abi-gen-check", "headers-gen-check"] {
        s.gen_prechecks = [c.to_string()].into();
        assert!(run_gen_prechecks(root, &log, &s).is_empty(), "{c} on the consistent tree");
        assert_eq!(run_gen_prechecks(&empty, &log, &s), [c], "{c} on a tree without spec/abi");
        assert_eq!(run_prechecks_or_stop(root, &log, &s), Ok(()), "{c}: green, the run goes on");
        assert_eq!(run_prechecks_or_stop(&empty, &log, &s), Err(format!("a generator precheck failed: {c}")), "{c}: red stops the run");
    }
    assert_eq!(run_prechecks_or_stop(&empty, &log, &Selection::default()), Ok(()), "nothing selected");
    let _ = fs::remove_dir_all(&empty);
}

#[test]
fn header_change_maps_to_users_or_escalates_and_k5_always_runs() {
    let (_, s) = sel(&["csys/include/niji_csys.h"]);
    assert!(!s.no_escalation() && s.k5, "no diff available: FULL, K5 flagged");
    let (_, s) = sel(&["crates/boundary/src/ffi.rs"]);
    assert!(s.k5, "ffi.rs changed: K5");
    let (_, s) = sel(&["csys/src/machine/new_file.S"]);
    assert!(s.k5, "csys/src/machine changed: K5");
    let (_, s) = sel(&["crates/core/src/lib.rs"]);
    assert!(!s.k5, "unrelated change: no K5");
    // With a diff: some symbol defined by an assembly source and used by Rust maps; a struct line does not.
    let mut probe = Repo::load(&root());
    let syms: Vec<String> = probe.csys_refs.keys().filter(|k| k.starts_with("niji_")).cloned().collect();
    let mut mapped = false;
    for sym in &syms {
        probe.hdr_diff = Some(format!("diff --git a/csys/include/niji_csys.h b/csys/include/niji_csys.h\n+void {sym}(void);\n"));
        let mut sel = Selection::default();
        if header_map(&probe, "csys/include/niji_csys.h", &mut sel) {
            // A user of the symbol may itself escalate (csys_user follows it as a changed file): try the next one.
            if sel.no_escalation() && !sel.clippy.is_empty() {
                mapped = true;
                break;
            }
        }
    }
    assert!(mapped, "no csys symbol maps (the rule never fires)");
    probe.hdr_diff = Some("diff --git a/csys/include/niji_csys.h b/csys/include/niji_csys.h\n+struct niji_s {\n".into());
    assert!(!header_map(&probe, "csys/include/niji_csys.h", &mut Selection::default()));
}

fn sel(files: &[&str]) -> (&'static Repo, Selection) {
    let repo = repo();
    let s = select(repo, &files.iter().map(|s| s.to_string()).collect::<Vec<_>>());
    (repo, s)
}

fn has_test(s: &Selection, name: &str) -> bool {
    s.tests.keys().any(|(_, t)| t == name)
}

// XTASK-AFFECTED-LAYOUT, no spec clause: the start-up layout tests measure the whole static image, so every change
// linked into libc.a selects them in the direct and wide tiers (a libm change moved start-up pages and its own
// gate never ran them, CI trains 582/583); a docs change and another crate's test do not. Code built only into
// ld.so selects the image-wide tests alone (D-X.240: the loader's system calls run under the server profiles).
#[test]
fn image_changes_select_the_start_up_layout_tests() {
    // The image-wide tests (the sandbox tier) go with them, the direct tier included.
    let state = |s: &Selection| LAYOUT_TESTS.iter().chain(IMAGE_WIDE_TESTS).map(|(k, t)| s.tests.contains_key(&(k.to_string(), t.to_string()))).collect::<Vec<_>>();
    for tier in [Tier::Direct, Tier::Wide] {
        for f in ["crates/math/src/classify.rs", "crates/math/src/coeffs/trig.rs", "crates/ld/src/map.rs", "crates/kernel/src/fd.rs", "csys/src/machine/barrier.S", "crates/boundary/src/posix/s10_math.tsv"] {
            let s = select_tier(repo(), &[f.to_string()], tier);
            assert!(state(&s).iter().all(|&b| b), "{f} ({tier:?}) is linked into libc.a: the start-up layout tests must run: {:?}", s.tests.keys().collect::<Vec<_>>());
        }
    }
    // The direct tier (the default gate, and CI's attribution): the wide tier's own rule 4 still selects every
    // target that carries no section, the layout tests among them, for any boundary change.
    {
        let tier = Tier::Direct;
        for f in ["docs/benchmarks.md", "crates/math/tests/fast64.rs", "crates/native/src/aio.rs", "crates/boundary/src/ldconfig.rs"] {
            let s = select_tier(repo(), &[f.to_string()], tier);
            assert!(state(&s).iter().all(|&b| !b), "{f} ({tier:?}) cannot reach libc.a: no start-up layout test: {:?}", state(&s));
        }
    }
    // Code built only into ld.so (by its manifest's features, and the product crate itself) moves no libc.a page,
    // but makes every dynamic program's first system calls: the sandbox tier, without the layout tests.
    let wide = |s: &Selection| IMAGE_WIDE_TESTS.iter().all(|(k, t)| s.tests.contains_key(&(k.to_string(), t.to_string())));
    let layout = |s: &Selection| LAYOUT_TESTS.iter().any(|(k, t)| s.tests.contains_key(&(k.to_string(), t.to_string())));
    for f in ["crates/boundary/src/ld.rs", "crates/boundary/src/ld/link.rs", "crates/boundary/src/arch/mod.rs", "crates/ld-so/src/lib.rs", "crates/ld-so/Cargo.toml"] {
        let s = select_tier(repo(), &[f.to_string()], Tier::Direct);
        assert!(wide(&s) && !layout(&s), "{f} is linked into ld.so only: the sandbox tier, no layout test: {:?}", s.tests.keys().collect::<Vec<_>>());
    }
}

// XTASK-AFFECTED-LAYOUT, no spec clause: the image model follows the manifests (normal dependencies only, the
// libc product's features), and the list of layout tests names real targets and every products test that counts
// a static program's page faults (a new fault bound left out of the list would go unselected again).
#[test]
fn image_model_and_layout_test_list_follow_the_tree() {
    let r = repo();
    for d in ["crates/boundary", "crates/math", "crates/ld", "crates/core", "crates/kernel", "crates/mem"] {
        assert!(r.image.dirs.contains(d), "{d} is linked into libc.a: {:?}", r.image.dirs);
    }
    for d in ["crates/native", "crates/mathtools", "crates/spectest", "xtask"] {
        assert!(!r.image.dirs.contains(d), "{d} is not linked into libc.a");
    }
    assert!(r.image.off.contains(&("niji-boundary".into(), "ld".into())) && !r.image.off.contains(&("niji-boundary".into(), "runtime".into())), "{:?}", r.image.off);
    // ld.so by the same reading of its own manifest: boundary with `ld`, not `runtime` or `ldconfig`.
    assert!(r.loader.own == "crates/ld-so/" && r.image.own == "crates/libc-so/", "{} {}", r.loader.own, r.image.own);
    assert!(["crates/boundary", "crates/ld", "crates/kernel"].iter().all(|d| r.loader.dirs.contains(*d)) && !r.loader.dirs.contains("crates/native"), "{:?}", r.loader.dirs);
    let off = |m: &str| r.loader.off.contains(&("niji-boundary".to_string(), m.to_string()));
    assert!(!off("ld") && !off("arch") && off("runtime") && off("ldconfig"), "{:?}", r.loader.off);
    for (k, t) in LAYOUT_TESTS {
        assert!(r.targets.iter().any(|x| x.krate == *k && x.name == *t && x.products), "{k}::{t} is no products test target");
    }
    // The ld tests that run the built `ld.so` from the products directory use the products
    // (TB-FOREIGN-SAFETY-6: a plant in ld.rs was tested against an unmutated `ld.so`).
    for t in ["tls", "ldso_run", "ldso_link", "init_order", "map", "search_cache"] {
        assert_eq!(r.test_uses_products(Some("niji-ld"), t), Some(true), "niji-ld::{t} runs the built ld.so");
    }
    for t in r.targets.iter().filter(|t| t.products && t.text[..t.own].contains("fault_count") && t.text[..t.own].contains("-static")) {
        assert!(LAYOUT_TESTS.contains(&(t.krate.as_str(), t.name.as_str())), "{}::{} counts a static program's faults: add it to LAYOUT_TESTS", t.krate, t.name);
    }
    let deps = link_deps("[dependencies]\na = { path = \"../a\", default-features = false, features = [\"x\", \"y\"] }\nb = { workspace = true }\n[dev-dependencies]\nc = \"1\"\n[target.'cfg(unix)'.dependencies]\nd = \"1\"\n");
    assert_eq!(deps.get("a"), Some(&Some(["x".to_string(), "y".to_string()].into())));
    assert_eq!((deps.get("b"), deps.contains_key("c"), deps.contains_key("d")), (Some(&None), false, true));
    assert_eq!(features_on("[features]\nruntime = [\"export\"]\nselftest = [\"niji/selftest\"]\n", &["runtime".to_string()].into()), ["default", "export", "runtime"].iter().map(|s| s.to_string()).collect());
    assert_eq!(feature_gated_modules("#[cfg(feature = \"ld\")]\npub mod ld;\n#[cfg(any(feature = \"ld\"))]\nmod a;\nmod b;\n"), vec![("ld".to_string(), "ld".to_string())]);
}

// XTASK-AFFECTED-LOADER, no spec clause: niji-math's tests take boundary with `selftest` only, and boundary uses
// niji-ld only in modules the libc and ld.so products build (`bootstrap`, `ld`, `arch`), so a loader change does
// not select niji-math's suites (DL-INIT-ORDER-2's gate ran them for 2203 s); the loader's own tests, boundary's,
// the conformance programs and the start-up layout tests still run. A math change, and a change to niji-rt
// (which both the loader and niji-math link), still select niji-math.
#[test]
fn a_loader_change_does_not_select_the_math_suites() {
    // niji-math's own suites, and its products tests, now modules of the math area of niji-products.
    let math = |s: &Selection| {
        s.tests.keys().any(|(k, t)| k == "niji-math" || (k == crate::products_area::PACKAGE && crate::products_area::area_of(t) == Some("math"))) || s.libs.contains_key("niji-math")
    };
    for tier in [Tier::Direct, Tier::Wide] {
        for f in ["crates/ld/src/lib.rs", "crates/ld/src/init.rs", "crates/ld/src/boot.rs"] {
            let s = select_tier(repo(), &[f.to_string()], tier);
            assert!(s.no_escalation() && !math(&s), "{f} ({tier:?}) is loader code: no niji-math suite: {:?} {:?}", s.libs.keys().collect::<Vec<_>>(), s.tests.keys().filter(|(k, _)| k == "niji-math" || k == crate::products_area::PACKAGE).collect::<Vec<_>>());
        }
        let s = select_tier(repo(), &["crates/ld/src/lib.rs".to_string()], tier);
        assert!(s.tests.keys().any(|(k, _)| k == "niji-ld") && s.libs.contains_key("niji-boundary") && s.conf.len() == repo().conf.len() && has_test(&s, LAYOUT_TESTS[0].1), "{tier:?}: the loader's own tests, boundary's, every conformance program and the layout tests: {:?}", s.tests.keys().collect::<Vec<_>>());
        for f in ["crates/math/src/lib.rs", "crates/rt/src/lib.rs"] {
            let s = select_tier(repo(), &[f.to_string()], tier);
            assert!(math(&s) && s.tests.keys().any(|(k, t)| k == crate::products_area::PACKAGE && t == "elem_products"), "{f} ({tier:?}): niji-math's suites run");
        }
        let s = select_tier(repo(), &["crates/rt/src/lib.rs".to_string()], tier);
        assert!(s.tests.keys().any(|(k, _)| k == "niji-ld"), "niji-rt ({tier:?}): the loader's suites run too");
    }
    let r = repo();
    assert!(r.dependents("niji-ld").contains("niji-boundary") && !r.dependents("niji-ld").contains("niji-math"), "{:?}", r.dependents("niji-ld"));
    // AFFECTED-SELECTION-FOLLOWUPS red-before-green: a file only ld.so is built from (boundary's `ld`, `arch`, the
    // ld.so product crate) selects the niji-ld tests that run the built ld.so and the sandbox tier, in both tiers;
    // before, `ld/exec_stack.rs` selected none of them. One reading of ld.so's manifest (`Repo::loader`) decides
    // both. Boundary's other product-only modules (`selftest`, `ldconfig`, `localedef`) are not ld.so's, and
    // `bootstrap` (`any(runtime, ld)`) is libc.a's too.
    let src = |m: &str| format!("crates/boundary/src/{m}.rs");
    assert!(["ld", "ld/link", "arch/mod"].iter().all(|m| r.loader_only(&src(m))) && r.loader_only("crates/ld-so/src/lib.rs"), "built into ld.so only: {:?}", r.loader.off);
    assert!(["selftest", "ldconfig", "localedef", "bootstrap", "runtime", "lib"].iter().all(|m| !r.loader_only(&src(m))) && !r.loader_only("crates/ld/src/lib.rs"), "not ld.so only: {:?}", r.loader.off);
    let ldso: BTreeSet<_> = r.targets.iter().filter(|t| t.krate == "niji-ld" && t.products).map(|t| ("niji-ld".to_string(), t.name.clone())).collect();
    assert!(ldso.contains(&("niji-ld".to_string(), "exec_stack".to_string())) && ldso.len() >= 20, "{ldso:?}");
    let sandbox = |s: &Selection| IMAGE_WIDE_TESTS.iter().all(|(k, t)| s.tests.contains_key(&(k.to_string(), t.to_string())));
    for tier in [Tier::Direct, Tier::Wide] {
        for f in ["crates/boundary/src/ld/exec_stack.rs", "crates/boundary/src/ld/entry.rs", "crates/boundary/src/arch/mod.rs", "crates/ld-so/src/lib.rs", "crates/ld-so/Cargo.toml"] {
            let s = select_tier(r, &[f.to_string()], tier);
            assert!(sandbox(&s) && ldso.iter().all(|k| s.tests.contains_key(k)), "{f} ({tier:?}): {:?}", ldso.difference(&s.tests.keys().cloned().collect()).collect::<Vec<_>>());
        }
        let s = select_tier(r, &["crates/boundary/src/selftest.rs".to_string()], tier);
        assert!(!s.tests.keys().any(|(k, _)| k == "niji-ld"), "selftest ({tier:?}) is not in ld.so: {:?}", s.tests.keys().filter(|(k, _)| k == "niji-ld").collect::<Vec<_>>());
    }
    let gates = module_gates("#[cfg(any(feature = \"runtime\", feature = \"ld\"))]\nmod bootstrap;\n#[cfg(feature = \"ld\")]\npub mod ld;\n#[cfg(not(feature = \"x\"))]\nmod a;\n#[cfg(test)]\nmod b;\nmod c;\n");
    assert_eq!(gates, vec![(["ld".to_string(), "runtime".to_string()].into(), "bootstrap".to_string()), (["ld".to_string()].into(), "ld".to_string())]);
    let ws = dep_edges("[workspace.dependencies]\nb = { path = \"b\" }\n", "workspace.dependencies", None);
    let dev = dep_edges("[dev-dependencies]\nb = { workspace = true, features = [\"t\"] }\nu = { workspace = true }\n[dependencies]\nn = \"1\"\n", "dev-dependencies", Some(&ws));
    assert_eq!((dev.get("b"), dev.get("u"), dev.contains_key("n")), (Some(&Some(["t".to_string()].into())), Some(&None), false));
}

#[test]
fn model_has_the_workspace() {
    let repo = repo();
    assert!(repo.crates.iter().any(|c| c.name == "niji-boundary"));
    assert!(repo.dependents("niji").contains("niji-boundary"), "boundary depends on core");
    assert!(repo.dependents("niji").contains("niji"), "a crate depends on itself here");
    assert!(repo.dependents("niji-kernel").contains("niji-math") || repo.dependents("niji-kernel").contains("niji-boundary"));
    assert!(repo.targets.len() > 100 && repo.conf.len() > 50, "{} targets, {} conformance", repo.targets.len(), repo.conf.len());
}

#[test]
fn escalations() {
    for f in [
        "csys/src/x.c",
        "crates/abi/src/lib.rs",
        "Cargo.toml",
        "Cargo.lock",
        "crates/core/Cargo.toml",
        "crates/boundary/build.rs",
        "rust-toolchain.toml",
        "xtask/src/main.rs",
        "xtask/src/unicode.rs",
        "spec/clauses.tsv",
        "spec/abi/layouts.tsv",
        "include/niji/native.h",
        "crates/core/src/unicode/tables.rs",
        // XTASK-AFFECTED-MATH(-2): the math generated files outside the mapped set still escalate.
        "crates/math/fits/fast32_tables_gen.py",
        "crates/math/fits/sub/x.fit",
        "crates/math/fits/removed_in_this_change.fit",
        "crates/mathtools/src/sub/tables.rs",
        "crates/math/src/coeffs/sub/x.rs",
        "csys/src/adapter/math_libm.h",
        "csys/src/adapter/other.c",
        "crates/core/src/foo_gen.rs",
        "crates/libc-so/src/lib.rs",
        "scripts/anything.sh",
        "somewhere/unknown.bin",
    ] {
        let (_, s) = sel(&[f]);
        assert!(!s.no_escalation(), "{f} must escalate to full");
    }
}

// XTASK-AFFECTED-MATH (ruling #3188), no spec clause: a change of the math export wiring or of a generated
// coefficient file selects the math export tests and the generator's check, not FULL, in the direct and wide tiers.
#[test]
fn math_wiring_and_coefficients_select_the_math_suites_not_full() {
    let math_set: &[(&str, &str)] = &[
        ("niji-boundary", "s10_math_symbols"),
        ("niji-boundary", "math_fma_paths"),
        ("niji-boundary", "libm_fma_select"),
        ("niji-math", "s10_math_clauses"),
        (crate::products_area::PACKAGE, "special_products"),
        (crate::products_area::PACKAGE, "elem_products"),
        ("niji-math", "fast64"),
    ];
    for (f, cmd) in [
        (MATH_TSV, "math-gen --check"),
        (MATH_GEN, "math-gen --check"),
        ("csys/src/adapter/math_libm.c", "math-gen --check"),
        ("crates/math/src/coeffs/trig.rs", "tables --check"),
        ("crates/math/src/coeffs/fast32_sin.rs", "tables --check"),
    ] {
        for tier in [Tier::Direct, Tier::Wide] {
            let s = select_tier(repo(), &[f.to_string()], tier);
            assert!(s.no_escalation(), "{f} ({tier:?}) must not escalate: {:?}", s.full);
            assert!(s.xtask_cmds.contains(cmd), "{f} ({tier:?}): `cargo xtask {cmd}` not selected: {:?}", s.xtask_cmds);
            for (c, t) in math_set {
                assert!(s.tests.contains_key(&(c.to_string(), t.to_string())), "{f} ({tier:?}): {c}::{t} not selected");
            }
            // Every niji-math suite, and every target whose own source names the math exports or libm.
            for t in repo().targets.iter().filter(|t| {
                let own = &t.text[..t.own.min(t.text.len())];
                t.krate == MATH_CRATE || own.contains("s10_math") || own.contains("libm")
            }) {
                assert!(s.tests.contains_key(&(t.krate.clone(), t.name.clone())), "{f} ({tier:?}): {}::{} not selected", t.krate, t.name);
            }
            assert!(s.libs.contains_key("niji-boundary") && s.libs.contains_key("niji-math"), "{f} ({tier:?}): unit tests {:?}", s.libs.keys());
            // Targeted, not everything: a test of another section stays out.
            assert!(!s.tests.contains_key(&("niji-core".to_string(), "s04_strings_clauses".to_string())), "{f} ({tier:?}) selected a string test");
        }
    }
    // The coefficient family's users come from the `coeffs` module: its one-hop users' targets are a subset.
    let c = select_tier(repo(), &["crates/math/src/coeffs/trig.rs".to_string()], Tier::Direct);
    let m = select_tier(repo(), &["crates/math/src/coeffs.rs".to_string()], Tier::Direct);
    for k in m.tests.keys() {
        assert!(c.tests.contains_key(k), "coeffs/trig.rs misses {k:?}, which a change of coeffs.rs selects");
    }
}

// D-X.39, no spec clause: each generator input under crates/mathtools/src/ selects its own mapping and the
// check of every generated set it feeds (remez: all fits in one `remez --check`; tables: `tables --check` and
// `kernel-index --check`); the comparison tool's sources select neither. Not FULL, in the direct and wide tiers.
#[test]
fn mathtools_generator_inputs_select_their_checks() {
    let all_fits = format!("remez --check {}", repo().fits.iter().map(String::as_str).collect::<Vec<_>>().join(" "));
    assert!(repo().fits.len() > 1, "the fit files of the tree: {:?}", repo().fits);
    let both: &[&str] = &[&all_fits, "tables --check", "kernel-index --check"];
    let remez: &[&str] = &[&all_fits];
    let tables: &[&str] = &["tables --check", "kernel-index --check"];
    let cases: &[(&str, &[&str])] = &[
        ("crates/mathtools/src/remez.rs", remez),
        ("crates/mathtools/src/bin/remez.rs", remez),
        ("crates/mathtools/src/bessel_tables.rs", tables),
        ("crates/mathtools/src/gamma_tables.rs", tables),
        ("crates/mathtools/src/special_tables.rs", tables),
        ("crates/mathtools/src/bin/tables.rs", tables),
        ("crates/mathtools/src/lib.rs", both),
        ("crates/mathtools/src/mp/func.rs", both),
        ("crates/mathtools/src/mp/nat.rs", both),
        ("crates/mathtools/src/cmp.rs", &[]),
        ("crates/mathtools/src/cplx.rs", &[]),
        ("crates/mathtools/src/bin/mathcmp.rs", &[]),
    ];
    for tier in [Tier::Direct, Tier::Wide] {
        for (f, want) in cases {
            assert!(root().join(f).is_file(), "{f} is not in the tree");
            let s = select_tier(repo(), &[f.to_string()], tier);
            assert!(s.no_escalation(), "{f} ({tier:?}) must not escalate: {:?}", s.full);
            assert!(s.libs.contains_key("niji-mathtools"), "{f} ({tier:?}): its own unit tests {:?}", s.libs.keys());
            let checks: BTreeSet<&str> = s.xtask_cmds.iter().map(String::as_str).filter(|c| c.starts_with("remez") || c.starts_with("tables") || c.starts_with("kernel-index")).collect();
            assert_eq!(checks, want.iter().copied().collect::<BTreeSet<_>>(), "{f} ({tier:?})");
        }
    }
}

// XTASK-AFFECTED-MATH-2 (ruling #3204), no spec clause: a fit file selects its family's math set (everything its
// generated coefficient file selects) plus `remez --check <fit>`; the tables generator selects its own mapping as a
// niji-mathtools source, the whole math set, `tables --check` and `kernel-index --check`. Not FULL, in the direct
// and wide tiers.
#[test]
fn math_fits_and_tables_generator_select_the_math_set_not_full() {
    let fit = "crates/math/fits/fast32_sin.fit";
    assert!(repo().fits.contains(fit), "the fit files of the tree: {:?}", repo().fits);
    for tier in [Tier::Direct, Tier::Wide] {
        let coeffs = select_tier(repo(), &["crates/math/src/coeffs/fast32_sin.rs".to_string()], tier);
        for (f, cmds) in [
            (fit, &["remez --check crates/math/fits/fast32_sin.fit", "tables --check"][..]),
            (MATH_TABLES_GEN, &["tables --check", "kernel-index --check"][..]),
        ] {
            let s = select_tier(repo(), &[f.to_string()], tier);
            assert!(s.no_escalation(), "{f} ({tier:?}) must not escalate: {:?}", s.full);
            for cmd in cmds {
                assert!(s.xtask_cmds.contains(*cmd), "{f} ({tier:?}): `cargo xtask {cmd}` not selected: {:?}", s.xtask_cmds);
            }
            // Everything the family's coefficient file selects (the math export suites, every niji-math suite).
            for k in coeffs.tests.keys() {
                assert!(s.tests.contains_key(k), "{f} ({tier:?}) misses {k:?}, which coeffs/fast32_sin.rs selects");
            }
            for k in coeffs.libs.keys().chain(coeffs.clippy.keys()) {
                assert!(s.libs.contains_key(k) || s.clippy.contains_key(k), "{f} ({tier:?}) misses the crate {k}");
            }
            assert!(!s.tests.contains_key(&("niji-core".to_string(), "s04_strings_clauses".to_string())), "{f} ({tier:?}) selected a string test");
        }
        // The generator is also a niji-mathtools source: its own crate's unit tests and its ordinary mapping.
        let s = select_tier(repo(), &[MATH_TABLES_GEN.to_string()], tier);
        assert!(s.libs.contains_key("niji-mathtools"), "{MATH_TABLES_GEN} ({tier:?}): unit tests {:?}", s.libs.keys());
        let mut own = Selection { direct: tier == Tier::Direct, ..Selection::default() };
        ordinary_mapping(repo(), MATH_TABLES_GEN, &mut own);
        assert!(own.libs.contains_key("niji-mathtools"), "the ordinary mapping of {MATH_TABLES_GEN} ({tier:?}): {:?}", own.libs.keys());
        for k in own.libs.keys() {
            assert!(s.libs.contains_key(k), "{MATH_TABLES_GEN} ({tier:?}) misses the unit tests of {k} of its own mapping");
        }
        for k in own.tests.keys() {
            assert!(s.tests.contains_key(k), "{MATH_TABLES_GEN} ({tier:?}) misses {k:?} of its own mapping");
        }
        for k in own.conf.keys() {
            assert!(s.conf.contains_key(k), "{MATH_TABLES_GEN} ({tier:?}) misses the program {k} of its own mapping");
        }
    }
}

// TS-2b: the exact output of an empty nextest run, as `cargo xtask nextest -p niji-ld` prints it.
const NO_TESTS: &str = "== test -p niji-ld\n    Finished `test` profile [unoptimized + debuginfo] target(s) in 0.69s\n────────────\n Nextest run ID fcec0948 with nextest profile: default\n    Starting 0 tests across 1 binary\n────────────\n     Summary [   0.000s] 0 tests run: 0 passed, 0 skipped\nerror: no tests to run\n(hint: use `--no-tests` to customize)\ntest result: FAILED. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.000s (nextest)\nxtask nextest: cd \"/h/w/b\" && \"cargo\" \"nextest\" \"run\" \"-p\" \"niji-ld\" failed: exit status: 4\n";

#[test]
fn an_empty_selection_is_a_skip_and_a_real_failure_is_not() {
    assert!(no_tests_only(NO_TESTS));
    assert_eq!(classify_step(false, NO_TESTS, true), Outcome::Skipped);
    assert_eq!(classify_step(false, NO_TESTS, false), Outcome::Failed, "only test steps may skip");
    assert_eq!(classify_step(true, "", true), Outcome::Ok);
    // A failed test, a build error, another exit status, and a bare empty-summary line are all FAILED.
    let failed_test = "     Summary [1s] 3 tests run: 2 passed, 1 failed, 0 skipped\n---- x::y stdout ----\ntest result: FAILED. 2 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out\nxtask nextest: cmd failed: exit status: 100\n";
    assert_eq!(classify_step(false, failed_test, true), Outcome::Failed);
    let build = "error[E0425]: cannot find value `x`\nerror: could not compile `niji-ld`\nxtask nextest: cmd failed: exit status: 101\n";
    assert_eq!(classify_step(false, build, true), Outcome::Failed);
    let zero_only = "test result: FAILED. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in ?s (nextest: no summary line - the run did not finish)\nxtask nextest: cmd failed: exit status: 101\n";
    assert_eq!(classify_step(false, zero_only, true), Outcome::Failed, "0 passed / 0 failed is not the message");
    assert_eq!(classify_step(false, &NO_TESTS.replace("exit status: 4", "exit status: 101"), true), Outcome::Failed);
    assert_eq!(classify_step(false, &format!("error: linker failed\n{NO_TESTS}"), true), Outcome::Failed, "another error line wins");
    assert_eq!(classify_step(false, "", true), Outcome::Failed, "no output is a failure");
}

#[test]
fn a_skipped_step_is_counted_apart_in_the_summary() {
    let relabelled = NO_TESTS.replace("error: no tests to run", "skipped: no tests to run").replace("test result: FAILED.", "no tests ran, so not a suite result:").replace("xtask nextest:", "xtask nextest (skipped):");
    let log = format!("test result: ok. 10 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out\n{relabelled}");
    let s = summary(&log);
    assert!(s.starts_with("suites: 1 (1 ok, 0 failed, 1 skipped); tests: 10 passed, 0 failed, 0 ignored"), "{s}");
    assert!(!s.contains("FAILED") && !s.contains("error"), "{s}");
}

// AFF-OWNER: whatever the module graph reaches, the suite of the crate that owns a changed source file runs.
#[test]
fn the_owning_crates_suite_is_always_selected() {
    let r = repo();
    let mut checked = 0;
    for c in r.crates.iter().filter(|c| c.dir != "xtask") {
        // The top-level files of each crate's src (one per module): the cheapest sweep that still reaches the
        // re-exported-module case (a `crates/core/src/error.rs` change handed to `wide` of another crate).
        let files: Vec<PathBuf> = sorted_dir(&root().join(&c.dir).join("src")).into_iter().filter(|p| p.extension().is_some_and(|e| e == "rs")).collect();
        for f in &files {
            let rel = f.strip_prefix(root()).unwrap_or(f).to_string_lossy().replace('\\', "/");
            let s = select(r, std::slice::from_ref(&rel));
            if s.no_escalation() {
                assert!(s.libs.contains_key(&c.name) || s.tests.keys().any(|(k, _)| *k == c.name), "{rel}: no suite of its crate `{}` selected: {s:?}", c.name);
                checked += 1;
            }
        }
    }
    assert!(checked > 20, "the sweep checked only {checked} files");
}

#[test]
fn docs_only_runs_no_tests() {
    for f in ["docs/differences-from-glibc.md", "plan/05.md", "handoff/process.md", "README.md", "spec/behaviour/x.md", "handoff/reports/PR-4.json", "tools/prof/prof.sh"] {
        let (_, s) = sel(&[f]);
        assert!(s.no_escalation() && s.tests.is_empty() && s.conf.is_empty() && s.libs.is_empty() && s.clippy.is_empty(), "{f}: {s:?}");
    }
}

// WEBSITE-LIBNIJI-ORG (D-X.187); no spec clause. A file of the site's sources is docs: no escalation, no tests, no
// xtask tests, and the site's own check beside `static`, in the direct and wide tiers. A docs change does not
// select the site's check (docs_paths_select_static_only). Paths are built at run time so this text names none.
#[test]
fn website_paths_select_the_site_check_only() {
    let files = ["build.py", "test_build.py", "static/style.css", "pages/home.html", "made-up/new.md"].map(|f| format!("{}/{f}", "website"));
    for f in files.iter().map(String::as_str) {
        for t in [Tier::Direct, Tier::Wide] {
            let s = tier(&[f], t);
            assert!(s.no_escalation() && s.tests.is_empty() && s.conf.is_empty() && s.libs.is_empty() && s.clippy.is_empty() && !s.xtask_tests, "{f} ({t:?}): {s:?}");
            assert_eq!(s.xtask_cmds, BTreeSet::from(["static".to_string(), "website".to_string()]), "{f} ({t:?})");
        }
    }
}

// XTASK-AFFECTED-DOCS-PATHS (D-X.35); no spec clause. A results table alone: `cargo xtask static`, no tests, in
// every tier but full (it used to escalate: "not a path the selection knows"). Paths are built at run time so this
// test's own text does not name them.
#[test]
fn docs_paths_select_static_only() {
    let made_up = ["results", "spec/security", "spec"].map(|d| format!("{d}/{}.md", "docs-paths-made-up"));
    for f in made_up.iter().map(String::as_str).chain(["results/timing-sweep-1105.md", "spec/ERRATA.md", "docs/benchmarks.md"]) {
        for t in [Tier::Direct, Tier::Wide] {
            let s = tier(&[f], t);
            assert!(s.no_escalation() && s.tests.is_empty() && s.conf.is_empty() && s.libs.is_empty() && s.clippy.is_empty() && !s.xtask_tests, "{f} ({t:?}): {s:?}");
            assert_eq!(s.xtask_cmds, BTreeSet::from(["static".to_string()]), "{f} ({t:?})");
        }
    }
    // A path cited only in comments (the tests that cite the threat model) is no read.
    let s = tier(&["spec/security/threat-model.md"], Tier::Direct);
    assert!(s.tests.is_empty() && s.libs.is_empty() && !s.xtask_tests, "{s:?}");
}

// XTASK-AFFECTED-DOCS-PATHS; no spec clause. A docs file that code reads selects its readers and nothing wider.
#[test]
fn docs_read_by_code_select_their_readers() {
    let has = |s: &Selection, k: &str, n: &str| s.tests.contains_key(&(k.to_string(), n.to_string()));
    for t in [Tier::Direct, Tier::Wide] {
        let s = tier(&["spec/behaviour/aio.glibc.txt"], t);
        assert!(s.no_escalation() && has(&s, crate::products_area::PACKAGE, "aio_products") && s.xtask_cmds.contains("static"), "{t:?}: {s:?}");
        assert!(!has(&s, crate::products_area::PACKAGE, "syslog_products"), "only the readers: {s:?}");
        // Read by a test target and by a crate's unit-test module (`pattern::regex_oracle_diff`).
        let s = tier(&["spec/behaviour/patterns.glibc.txt.gz"], t);
        assert!(has(&s, "niji", "regex_record") && has(&s, crate::products_area::PACKAGE, "patterns_products") && s.libs.contains_key("niji"), "{t:?}: {s:?}");
        // Read by this command (`Repo::load`) and no crate, so by this module's unit tests, not the whole xtask
        // suite (XTASK-DOC-READERS, D-X.219).
        let s = tier(&["docs/codemap/symbols.tsv"], t);
        assert!(s.no_escalation() && !s.xtask_tests && s.xtask_narrowed() && s.xtask_readers.units.contains_key("affected::"), "{t:?}: {s:?}");
    }
}

// XTASK-AFFECTED-TOOL-TESTS; no spec clause. The probe client is run by an xtask integration test that names it
// (`xtask/tests/probe_client.rs`): a change to the client alone selects that xtask test (it selected none), not the
// whole xtask suite (XTASK-DOC-READERS, D-X.219).
#[test]
fn direct_tier_tool_named_by_an_xtask_integration_test_selects_the_xtask_tests() {
    let s = tier(&["tools/probe/probe"], Tier::Direct);
    assert!(s.no_escalation() && !s.xtask_tests && s.xtask_narrowed() && s.xtask_readers.itests.contains_key("probe_client") && s.xtask_cmds.contains("static") && s.tests.is_empty() && s.libs.is_empty(), "{s:?}");
    assert!(s.notes.iter().any(|n| n.contains("xtask/tests/probe_client.rs")), "the reader is the integration test: {:?}", s.notes);
}

// XTASK-AFFECTED-TOOL-TESTS; no spec clause. TOOL_REACH row 1: the tools/hottext scripts no code names (a test lists
// the directory and reads each script; runner.sh's test runs canon_host.sh) select the xtask tests, and the
// products test that runs tools/hottext/ldso_trace.sh (which sources runner.sh and runs canon_host.sh) on a
// prefixed interpreter (LDSO-TRACE-PREFIX); only `.sh` files directly in the directory.
#[test]
fn direct_tier_hottext_scripts_reached_by_listing_select_the_xtask_tests() {
    let products = (crate::products_area::PACKAGE.to_string(), "hot_text_products".to_string());
    for f in ["tools/hottext/canon_host.sh", "tools/hottext/probe_text.sh", "tools/hottext/startup_data.sh", "tools/hottext/ldso_trace.sh"] {
        let s = tier(&[f], Tier::Direct);
        assert!(s.no_escalation() && s.xtask_tests && s.tests.keys().eq([&products]), "{f}: {s:?}");
        assert!(!s.notes.iter().any(|n| n.contains("xtask (xtask/src/affected.rs)")), "this module's table is no reader: {:?}", s.notes);
    }
    for f in ["tools/hottext/faultmap.py", "tools/hottext/probes/made-up.sh"] {
        let s = tier(&[f], Tier::Direct);
        assert!(!s.xtask_tests && s.tests.is_empty() && s.libs.is_empty(), "{f}: {s:?}");
    }
}

// XTASK-AFFECTED-TOOL-TESTS; no spec clause. TOOL_REACH row 2: tools/deb/copyright, which system.sh stages in the
// symbols-only run of deb_symbols_products, selects that test; the row names the file, not a prefix.
#[test]
fn direct_tier_deb_copyright_selects_the_deb_symbols_test() {
    let s = tier(&["tools/deb/copyright"], Tier::Direct);
    assert!(s.no_escalation() && has_test(&s, "deb_symbols_products") && !s.xtask_tests, "only the deb test, not this module's table: {s:?}");
    let s = tier(&["tools/deb/copyright.made-up"], Tier::Direct);
    assert!(!has_test(&s, "deb_symbols_products"), "{s:?}");
}

// XTASK-AFFECTED-TOOL-TESTS; no spec clause. TOOL_REACH row 3: the configuration files under tools/deb/system/,
// which system.sh stages in the same run, select deb_symbols_products; a deeper path does not.
#[test]
fn direct_tier_deb_system_files_select_the_deb_symbols_test() {
    for f in ["tools/deb/system/gai.conf", "tools/deb/system/nsswitch.conf"] {
        let s = tier(&[f], Tier::Direct);
        assert!(s.no_escalation() && has_test(&s, "deb_symbols_products") && !s.xtask_tests, "{f}: only the deb test: {s:?}");
    }
    let s = tier(&["tools/deb/system/made-up/x.conf"], Tier::Direct);
    assert!(!has_test(&s, "deb_symbols_products"), "{s:?}");
}

// D-X.240; no spec clause. TOOL_REACH row 6: a server profile or its expected calls, which the sandbox tier passes
// to the launcher it names, selects that tier; a deeper path does not.
#[test]
fn direct_tier_sandbox_profiles_select_the_sandbox_tier() {
    for f in ["tools/sandbox/profiles/docker-default.txt", "tools/sandbox/profiles/docker-default.expected"] {
        let s = tier(&[f], Tier::Direct);
        assert!(s.no_escalation() && has_test(&s, "sandbox_products") && !s.xtask_tests, "{f}: only the sandbox tier: {s:?}");
    }
    let s = tier(&["tools/sandbox/profiles/made-up/x.txt"], Tier::Direct);
    assert!(!has_test(&s, "sandbox_products"), "{s:?}");
}

// AFFECTED-PACKAGING-LD (D-X.196); no spec clause. The packages' libc.so/libm.so linker scripts under tools/deb/
// are packaging data (#7102: they were classed a libc.a linker input): each selects the packaging checks that read
// it, deb_manifest (lint requires every text row's file, the coexist build installs and check.sh compares it, the
// libm.so tests read both flavours), the system ones also deb_symbols_products (its symbols-only run installs
// libc6-dev's rows), and never the products build with the start-up layout tests or k5, in either per-fix tier.
#[test]
fn packaging_linker_scripts_select_the_packaging_checks_not_the_layout_tests() {
    for f in ["tools/deb/coexist/libc-so.ld", "tools/deb/coexist/libm-so.ld", "tools/deb/system/libc-so.ld", "tools/deb/system/libm-so.ld"] {
        assert!(root().join(f).is_file(), "{f}: the packaging script exists");
        assert!(matches!(classify(f), Some(Class::Docs)) && TrainClass::of(f) != TrainClass::Image, "{f}: not a link input");
        for t in [Tier::Direct, Tier::Wide] {
            let s = tier(&[f], t);
            assert!(s.no_escalation() && !s.k5 && !s.xtask_tests && has_test(&s, "deb_manifest"), "{f} ({t:?}): {s:?}");
            assert!(LAYOUT_TESTS.iter().all(|(_, n)| !has_test(&s, n)), "{f} ({t:?}): no start-up layout test: {s:?}");
            assert_eq!(has_test(&s, "deb_symbols_products"), f.starts_with("tools/deb/system/"), "{f} ({t:?}): {s:?}");
        }
    }
    // Only the scripts of the two flavour directories: a deeper file reaches nothing through the new rows.
    let s = tier(&["tools/deb/coexist/made-up/x.ld"], Tier::Direct);
    assert!(s.no_escalation() && !has_test(&s, "deb_manifest"), "{s:?}");
}

// AFFECTED-PACKAGING-LD (D-X.196); no spec clause. A linker script, version script or export list under crates/
// (a product crate's, or one another crate's link would take) is still a link input of the image: it escalates,
// and the per-fix tier runs the products build with the start-up layout tests and k5.
#[test]
fn a_crate_link_map_still_selects_the_start_up_layout_tests() {
    for f in ["crates/libc-so/libc.map", "crates/ld/src/ldso.lds", "crates/rt/start.ld", "crates/native/link/niji.version"] {
        assert!(matches!(classify(f), Some(Class::Full(_))) && TrainClass::of(f) == TrainClass::Image, "{f}");
        let s = tier(&[f], Tier::Direct);
        assert!(s.k5 && LAYOUT_TESTS.iter().all(|(_, n)| has_test(&s, n)), "{f}: {s:?}");
    }
}

// AFFECTED-PACKAGING-LD (D-X.196); no spec clause. A conformance helper's version script (HELPER-FLAGS
// `--version-script=dlf_v1.map`) takes the helpers' rule: every conformance program, the user among them; it is not
// a link input of the image (no escalation, no layout tests).
#[test]
fn a_conformance_helper_version_script_selects_the_conformance_programs() {
    let repo = repo();
    for f in ["conformance/c/helpers/dlf_v1.map", "conformance/c/helpers/dlf_v2.map"] {
        assert!(root().join(f).is_file(), "{f}: the helper file exists");
        let s = tier(&[f], Tier::Direct);
        assert!(s.no_escalation() && !s.k5 && s.conf.contains_key("s27_dlopen_failures") && s.conf.len() == repo.conf.len(), "{f}: {s:?}");
        assert!(LAYOUT_TESTS.iter().all(|(_, n)| !has_test(&s, n)), "{f}: {s:?}");
    }
}

// AFFECTED-PACKAGING-LD (D-X.196); no spec clause. niji-locale's `src/build.rs` is a module (`pub mod build`), not
// a build script: it takes its crate's ordinary mapping, not the build-configuration escalation. A `build.rs` at a
// package root still is build configuration.
#[test]
fn a_build_module_under_src_is_source_and_a_package_root_build_script_is_configuration() {
    let s = tier(&["crates/locale/src/build.rs"], Tier::Direct);
    assert!(s.no_escalation() && s.libs.contains_key("niji-locale"), "{s:?}");
    for f in ["crates/locale/src/build.rs", "crates/x/src/y/build.rs", "crates/x/tests/build.rs", "crates/x/examples/build.rs", "crates/x/benches/build.rs"] {
        assert!(!build_config(f), "{f}: a target's source");
    }
    for f in ["crates/boundary/build.rs", "crates/native/link/build.rs", "xtask/build.rs", "build.rs"] {
        assert!(build_config(f), "{f}: a package root's build script");
    }
    assert_eq!(TrainClass::of("crates/boundary/build.rs"), TrainClass::Config);
    assert_eq!(TrainClass::of("crates/locale/src/build.rs"), TrainClass::Unknown);
}

// XTASK-AFFECTED-DOCS-PATHS; no spec clause. Mixed with code: the code's selection as before, plus `static`.
#[test]
fn docs_mixed_with_code_select_as_before() {
    let doc = format!("results/{}.md", "docs-paths-made-up");
    assert!(!tier(&[doc.as_str(), "crates/abi/src/lib.rs"], Tier::Direct).no_escalation(), "code still escalates");
    for code in ["crates/kernel/src/lib.rs", "crates/products/tests/runtime/aio_products.rs", "conformance/c/fpu_control_own.c"] {
        for t in [Tier::Direct, Tier::Wide] {
            let (a, b) = (tier(&[code], t), tier(&[code, doc.as_str()], t));
            assert!(a.full == b.full && a.tests.keys().eq(b.tests.keys()) && a.conf.keys().eq(b.conf.keys()) && a.libs.keys().eq(b.libs.keys()) && a.xtask_tests == b.xtask_tests, "{code} ({t:?})");
            assert!(b.xtask_cmds.contains("static"), "{code} ({t:?})");
        }
    }
}

#[test]
fn names_path_needs_a_quoted_path_outside_comments() {
    assert!(names_path("let p = root.join(\"spec/behaviour/a.txt\");", "spec/behaviour/a.txt"));
    assert!(names_path("include_bytes!(\"../../spec/behaviour/a.txt\")", "spec/behaviour/a.txt"));
    for no in ["//! see spec/behaviour/a.txt", "    /// \"spec/behaviour/a.txt\"", " * \"spec/behaviour/a.txt\"", "let p = \"xspec/behaviour/a.txt\";"] {
        assert!(!names_path(no, "spec/behaviour/a.txt"), "{no}");
    }
    // A top-level file: a bare name in a list is no path; a joined or `/`-prefixed one is.
    assert!(!names_path("const SKIP: &[&str] = &[\"Makefile\", \"README.md\"];", "README.md"));
    assert!(names_path("root.join(\"README.md\")", "README.md") && names_path("\"../../README.md\"", "README.md"));
}

#[test]
fn xtask_and_bench_files_select_the_xtask_tests() {
    for f in ["bench/instr_limits.tsv", "bench/c/x.c", "benchmarks/a.md", "xtask/src/so.rs", "xtask/Cargo.toml"] {
        let (_, s) = sel(&[f]);
        assert!(s.xtask_tests, "{f} must select -p xtask: {s:?}");
    }
    let (_, s) = sel(&["bench/instr_limits.tsv"]);
    assert!(s.no_escalation() && s.tests.is_empty() && s.conf.is_empty(), "bench data selects only the xtask tests: {s:?}");
    assert!(!sel(&["fuzz/seeds/x"]).1.xtask_tests, "fuzz stays unselected");
}

// #4338: no spec clause (test-harness tooling). The fuzz workspace's manifest, lock and toolchain file never
// escalate to FULL (the build-configuration rule must not win over `fuzz/`); they select only `fuzz-check`.
#[test]
fn fuzz_workspace_files_select_only_fuzz_check() {
    for f in ["fuzz/Cargo.toml", "fuzz/Cargo.lock", "fuzz/rust-toolchain.toml", "fuzz/fuzz_targets/new_target.rs"] {
        let (_, s) = sel(&[f]);
        assert!(s.no_escalation(), "{f} must not escalate to FULL: {s:?}");
        assert!(s.tests.is_empty() && s.conf.is_empty() && !s.xtask_tests, "{f} selects no tests: {s:?}");
        assert!(s.xtask_cmds.contains("fuzz-check"), "{f} must select fuzz-check: {s:?}");
    }
    assert!(!sel(&["Cargo.toml"]).1.no_escalation(), "the root manifest still escalates");
    assert!(!sel(&["validation/Cargo.toml"]).1.no_escalation(), "only fuzz/ is a separate workspace");
}

// XTASK-AFFECTED-RECORDS (D-X.57): no spec clause. A record, a view input or the layout manifest selects its
// readers, never FULL and never nothing.
#[test]
fn records_select_the_xtask_tests_and_static_not_full() {
    let files = ["records/decisions/D-X/D-X.57.toml", "records/compat/COMPAT-1.toml", "records/saturation/x.toml", "records/views/s01.head.md", "records/views/h.tail.md", "records/views.toml"];
    for t in [Tier::Direct, Tier::Wide] {
        for f in files {
            let s = select_tier(repo(), &[f.to_string()], t);
            assert!(s.no_escalation(), "{f} ({t:?}) must not escalate: {s:?}");
            // XTASK-RECORD-READERS (D-X.209): the record readers, not the whole xtask suite.
            assert!(!s.xtask_tests && s.xtask_narrowed() && s.xtask_cmds.contains("static"), "{f} ({t:?}) must select the xtask tests that read records/ and `cargo xtask static`: {s:?}");
            for m in ["records::", "records::check::", "layout::", "compat_ids::", "trace::"] {
                assert!(s.xtask_readers.units.contains_key(m), "{f} ({t:?}): the reader module {m} must be selected: {:?}", s.xtask_readers.units);
            }
            assert!(!s.xtask_cmds.contains(LAYOUT_CHECK) && s.conf.is_empty() && !needs_products(repo(), &s), "{f} ({t:?}): no products for a record: {s:?}");
        }
    }
}

// XTASK-RECORD-READERS (D-X.209): no spec clause. A record change beside a file that gives the whole xtask suite
// keeps the whole suite (the narrowed set is not run on its own).
#[test]
fn a_record_beside_xtask_code_keeps_the_whole_xtask_suite() {
    let s = select_tier(repo(), &["records/compat/COMPAT-1.toml".to_string(), "xtask/src/trace.rs".to_string()], Tier::Direct);
    assert!(s.xtask_tests && !s.xtask_narrowed(), "{s:?}");
}

// XTASK-DOC-READERS (D-X.219): no spec clause. A doc or data file that only xtask code names selects the xtask
// tests that read it (its reader module's unit tests), never the whole suite; beside a file that gives the whole
// suite it keeps the whole suite; beside a record the two reader sets are joined.
#[test]
fn docs_read_only_by_xtask_select_their_readers_not_the_suite() {
    let cases = [("docs/RELEASE-NOTES.md", "oldname::"), ("spec/tools/table_keys.tsv", "table_keys::"), ("plan/headers-inventory.tsv", "visibility::"), ("spec/tools/header_check.py", "headers::slices::s12::")];
    for t in [Tier::Direct, Tier::Wide] {
        for (f, m) in cases {
            let s = select_tier(repo(), &[f.to_string()], t);
            assert!(s.no_escalation() && !s.xtask_tests && s.xtask_narrowed() && s.xtask_cmds.contains("static"), "{f} ({t:?}) must select its xtask readers and `cargo xtask static`, not the suite: {s:?}");
            assert!(s.xtask_readers.units.contains_key(m), "{f} ({t:?}): the reader module {m} must be selected: {:?}", s.xtask_readers.units);
        }
    }
    let s = select_tier(repo(), &["docs/RELEASE-NOTES.md".to_string(), "xtask/src/trace.rs".to_string()], Tier::Direct);
    assert!(s.xtask_tests && !s.xtask_narrowed(), "{s:?}");
    let s = select_tier(repo(), &["docs/RELEASE-NOTES.md".to_string(), "records/compat/COMPAT-1.toml".to_string()], Tier::Direct);
    for m in ["oldname::", "records::", "compat_ids::"] {
        assert!(s.xtask_narrowed() && s.xtask_readers.units.contains_key(m), "{m} must be selected for the pair: {:?}", s.xtask_readers.units);
    }
}

// XTASK-DOC-READERS (D-X.219): no spec clause. Over a small xtask: the reader module is selected whole, a test in
// another module that reaches the reader through a helper and a new integration test naming the file are selected,
// a test reaching no reader is not; a file a crate test or a crate source also names keeps the whole suite, and a
// file whose only xtask reader has no test the scan can find keeps it too.
#[test]
fn a_doc_read_only_by_xtask_selects_the_scanned_readers() {
    const F: &str = "docs/doc-readers-probe.tsv";
    let mut r = Repo { hdr_diff: None, xtask_diff: None, entry_diff: None, ..Repo::load(&root()) };
    r.xtask_texts = [
        ("xtask/src/rd.rs", format!("pub fn load(root: &Path) -> String {{\n    read(root.join(\"{F}\"))\n}}\n#[cfg(test)]\nmod tests {{\n    #[test]\n    fn t() {{}}\n}}\n")),
        ("xtask/src/user.rs", "#[cfg(test)]\nmod tests {\n    #[test]\n    fn reaches() {\n        crate::rd::load(p);\n    }\n\n    #[test]\n    fn does_not() {}\n}\n".to_string()),
        ("xtask/tests/new_reader.rs", format!("#[test]\nfn reads() {{\n    let t = std::fs::read_to_string(\"../{F}\");\n}}\n")),
        ("xtask/tests/other.rs", "#[test]\nfn runs() {}\n".to_string()),
    ]
    .into_iter()
    .map(|(p, t)| (p.to_string(), t))
    .collect();
    let s = select_tier(&r, &[F.to_string()], Tier::Direct);
    assert!(!s.xtask_tests && s.xtask_narrowed(), "{s:?}");
    assert_eq!(s.xtask_readers.units.keys().collect::<Vec<_>>(), ["rd::", "user::tests::reaches"], "{s:?}");
    assert_eq!(s.xtask_readers.itests.keys().collect::<Vec<_>>(), ["new_reader"], "{s:?}");
    let mut c = Repo { xtask_texts: r.xtask_texts.clone(), ..Repo { hdr_diff: None, xtask_diff: None, entry_diff: None, ..Repo::load(&root()) } };
    c.targets[0].text.push_str(&format!("\nconst P: &str = \"{F}\";\n"));
    let s = select_tier(&c, &[F.to_string()], Tier::Direct);
    assert!(s.xtask_tests && !s.xtask_narrowed() && s.tests.contains_key(&(c.targets[0].krate.clone(), c.targets[0].name.clone())), "a crate test reads it too: {s:?}");
    let mut n = Repo { xtask_texts: r.xtask_texts.clone(), ..Repo { hdr_diff: None, xtask_diff: None, entry_diff: None, ..Repo::load(&root()) } };
    n.nodes[0].text.push_str(&format!("\nconst P: &str = \"{F}\";\n"));
    assert!(select_tier(&n, &[F.to_string()], Tier::Direct).xtask_tests, "a crate source reads it too");
    r.xtask_texts = vec![("xtask/src/main.rs".to_string(), format!("fn main() {{\n    let _ = read(\"{F}\");\n}}\n"))];
    let s = select_tier(&r, &[F.to_string()], Tier::Direct);
    assert!(s.xtask_tests && !s.xtask_narrowed(), "no test found: the whole suite: {s:?}");
}

// XTASK-RECORD-READERS (D-X.209): no spec clause. The reader scan over a small xtask: a module whose code reads
// records/ is selected whole; a test elsewhere that reaches a reader through a helper (two hops, a `use` import) is
// selected by its path; a path classifier, a same-named local item, a name inside a string and a test that reaches
// no reader are not; an integration test running a command whose arm reads is selected, another is not.
#[test]
fn the_record_reader_scan_follows_helpers_and_skips_non_reads() {
    let texts: Vec<(String, String)> = [
        ("xtask/src/rd.rs", "pub fn load(root: &Path) -> String {\n    read(root.join(\"records/views.toml\"))\n}\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn t() {}\n}\n"),
        ("xtask/src/mid.rs", "use crate::rd::{load};\npub fn helper(r: &Path) -> String {\n    load(r)\n}\n"),
        ("xtask/src/user.rs", "pub fn local() {}\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn reaches() {\n        crate::mid::helper(p);\n    }\n\n    #[test]\n    fn does_not() {\n        super::local();\n    }\n}\n"),
        ("xtask/src/cls.rs", "fn is_rec(p: &str) -> bool {\n    p.starts_with(\"records/\")\n}\nconst T: [(&str, &str); 1] = [(\"records\", \"a label\")];\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn c() {\n        is_rec(\"x\");\n    }\n}\n"),
        ("xtask/src/same.rs", "fn load() {}\nconst SRC: &str = r#\"\nfn helper() { rd::load(x) }\n\"#;\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn s() {\n        load();\n    }\n}\n"),
        ("xtask/src/main.rs", "fn main() {\n    match cmd {\n        \"rd\" => rd::load(&root),\n        \"other\" => other::main(&root),\n    }\n}\n"),
        ("xtask/tests/it.rs", "#[test]\nfn runs() {\n    xtask(&[\"rd\"]);\n}\n"),
        ("xtask/tests/no.rs", "#[test]\nfn runs() {\n    xtask(&[\"other\"]);\n}\n"),
    ]
    .iter()
    .map(|(p, t)| (p.to_string(), t.to_string()))
    .collect();
    let r = record_readers(&texts);
    let units: Vec<&str> = r.units.keys().map(String::as_str).collect();
    assert_eq!(units, ["rd::", "user::tests::reaches"], "{r:?}");
    let itests: Vec<&str> = r.itests.keys().map(String::as_str).collect();
    assert_eq!(itests, ["it"], "{r:?}");
    assert!(r.units["user::tests::reaches"].contains("through mid::helper"), "the note says how: {r:?}");
}

// XTASK-RECORD-READERS (D-X.209): no spec clause. A module split into parts (`sp.rs` glob-importing `sp/<part>.rs`,
// each part `use super::*`): a part's bare call of a sibling's reader reads, the reading part selects the parent's unit
// tests (`sp::`, where its tests live), a test in `sp/tests.rs` that calls a reading helper bare is selected, a
// `tp/tests.rs` naming records selects `tp::` as when it was `tp.rs`'s own tests, a caller elsewhere reaches a part's
// item as `sp::<name>` (also from a command arm), and a bare name in an unrelated file does not resolve into the module.
#[test]
fn the_record_reader_scan_sees_a_split_module_as_one_scope() {
    let texts: Vec<(String, String)> = [
        ("xtask/src/sp.rs", "mod part;\nmod other;\nmod tests;\npub(crate) use self::part::*;\nuse other::*;\npub fn entry() {}\n"),
        ("xtask/src/sp/part.rs", "use super::*;\npub(crate) fn load(root: &Path) -> String {\n    read(root.join(\"records/views.toml\"))\n}\n"),
        ("xtask/src/sp/other.rs", "use super::*;\npub(crate) fn helper() -> String {\n    load(p)\n}\n"),
        ("xtask/src/sp/tests.rs", "use super::*;\n\n#[test]\nfn reaches() {\n    helper();\n}\n\n#[test]\nfn does_not() {\n    entry();\n}\n"),
        ("xtask/src/tp.rs", "mod tests;\npub fn f() {}\n"),
        ("xtask/src/tp/tests.rs", "use super::*;\n\n#[test]\nfn t() {\n    read(\"records/views.toml\");\n}\n"),
        ("xtask/src/far.rs", "#[cfg(test)]\nmod tests {\n    #[test]\n    fn bare() {\n        load();\n    }\n\n    #[test]\n    fn via_parent() {\n        crate::sp::helper();\n    }\n}\n"),
        ("xtask/src/main.rs", "fn main() {\n    match cmd {\n        \"sp\" => sp::load(&root),\n        \"other\" => far::run(),\n    }\n}\n"),
        ("xtask/tests/it.rs", "#[test]\nfn runs() {\n    xtask(&[\"sp\"]);\n}\n"),
        ("xtask/tests/no.rs", "#[test]\nfn runs() {\n    xtask(&[\"other\"]);\n}\n"),
    ]
    .iter()
    .map(|(p, t)| (p.to_string(), t.to_string()))
    .collect();
    let r = record_readers(&texts);
    let units: Vec<&str> = r.units.keys().map(String::as_str).collect();
    assert_eq!(units, ["far::tests::via_parent", "sp::", "sp::tests::reaches", "tp::"], "{r:?}");
    let itests: Vec<&str> = r.itests.keys().map(String::as_str).collect();
    assert_eq!(itests, ["it"], "{r:?}");
    assert_eq!(glob_uses("use super::*;\npub(crate) use self::a::*;\nuse b::*;\nuse std::fs::*;\n    use super::*;\n"), ["super", "a", "b"]);
}

// XTASK-DOC-READERS (D-X.219): no spec clause. Code naming a split module's root file (`xtask/src/so.rs`) reads
// every file of the module; a path elsewhere, or another module's file, is not named that way.
#[test]
fn a_split_module_part_is_named_by_its_root_file() {
    assert_eq!(module_root("xtask/src/so/ld.rs").as_deref(), Some("xtask/src/so.rs"));
    assert_eq!(module_root("xtask/src/so.rs"), None);
    assert_eq!(module_root("crates/core/src/a/b.rs"), None);
    let text = "let p = root.join(\"xtask/src/so.rs\");\n";
    assert!(names_file(text, "xtask/src/so/ld.rs") && names_file(text, "xtask/src/so.rs"));
    assert!(!names_file(text, "xtask/src/bench/rows.rs") && !names_file("// xtask/src/so.rs\n", "xtask/src/so/ld.rs"));
}

// no spec clause (tooling): a file of a split xtask module selects what its root file does in both tiers (the module
// lists name the root: XTASK_AUDITS, STATIC_CHECKERS, IMAGE_TOOLS, the train's FULL rules), up to its own name.
#[test]
fn a_split_module_part_selects_as_its_root_file() {
    let parts = [("xtask/src/plants/judge.rs", "xtask/src/plants.rs"), ("xtask/src/so/ld.rs", "xtask/src/so.rs"), ("xtask/src/bench/compare.rs", "xtask/src/bench.rs"), ("xtask/src/headers/emit.rs", "xtask/src/headers.rs"), ("xtask/src/affected/repo.rs", "xtask/src/affected.rs")];
    for t in [Tier::Direct, Tier::Wide] {
        for (part, root) in parts {
            let s = |f: &str| format!("{:?}", select_tier(repo(), &[f.to_string()], t)).replace(f, "<file>");
            assert_eq!(s(part), s(root), "{t:?}: {part} selects other than {root}");
        }
    }
    // A FULL root hides the image rule (`IMAGE_TOOLS`): ask it directly.
    for (part, root) in parts {
        assert_eq!(repo().reaches_image(part), repo().reaches_image(root), "{part} reaches the image other than {root}");
    }
    assert!(repo().reaches_image("xtask/src/so/ld.rs"), "so.rs links the image: its parts do too");
}

// XTASK-RECORD-READERS: no spec clause. String contents are blanked at the same byte offsets.
#[test]
fn blank_strings_keeps_offsets_and_code() {
    let code = "let a = \"x\\\"y\"; let b = r#\"fn main() {}\n\"#; let c = '\"'; f(a)";
    let b = blank_strings(code);
    assert_eq!(b.len(), code.len());
    assert!(!b.contains("main") && !b.contains('y') && b.contains("f(a)") && b.contains('\n'), "{b:?}");
}

#[test]
fn the_layout_manifest_selects_layout_check_not_full() {
    for t in [Tier::Direct, Tier::Wide] {
        let s = select_tier(repo(), &[LAYOUT_CONSUMERS[0].to_string()], t);
        assert!(s.no_escalation(), "{t:?}: must not escalate: {s:?}");
        assert!(s.xtask_cmds.contains(LAYOUT_CHECK) && needs_products(repo(), &s), "{t:?}: must run `cargo xtask {LAYOUT_CHECK}` on fresh products: {s:?}");
        assert!(s.xtask_tests && s.xtask_cmds.contains("static"), "{t:?}: must run the xtask unit tests and `cargo xtask static`: {s:?}");
    }
}

#[test]
fn own_module_runs_only_xtask_tests() {
    let (_, s) = sel(&["xtask/src/affected.rs"]);
    assert!(s.no_escalation() && s.xtask_tests && s.tests.is_empty() && s.conf.is_empty());
}

#[test]
fn a_test_file_selects_its_target() {
    let (_, s) = sel(&["crates/products/tests/text/printf_products.rs"]);
    assert!(s.no_escalation() && s.tests.len() == 1 && has_test(&s, "printf_products"), "{s:?}");
    assert!(s.conf.is_empty() && s.clippy.contains_key(crate::products_area::PACKAGE));
    let (_, s) = sel(&["crates/core/tests/s07_locale_clauses.rs"]);
    assert!(s.no_escalation() && s.tests.len() == 1 && has_test(&s, "s07_locale_clauses") && s.clippy.contains_key("niji"), "{s:?}");
}

#[test]
fn a_support_file_selects_the_targets_that_name_it() {
    let (_, s) = sel(&["crates/core/tests/oracle/printf_diff.c"]);
    assert!(has_test(&s, "printf_products"), "{s:?}");
}

#[test]
fn a_conformance_program_selects_itself_and_the_tests_naming_it() {
    let (_, s) = sel(&["conformance/c/s12_printf.c"]);
    assert!(s.conf.contains_key("s12_printf") && s.conf.len() == 1);
    assert!(has_test(&s, "s12_stdio_clauses"), "the clause test reads its output: {s:?}");
    let (repo, s) = sel(&["conformance/run.sh"]);
    assert_eq!(s.conf.len(), repo.conf.len());
    assert!(s.tests.is_empty());
}

#[test]
fn root_and_infrastructure_files_are_wide() {
    for f in ["crates/core/src/lib.rs", "crates/kernel/src/lib.rs", "crates/rt/src/sync.rs", "crates/mem/src/lib.rs"] {
        let (repo, s) = sel(&[f]);
        assert!(s.no_escalation(), "{f}");
        assert_eq!(s.conf.len(), repo.conf.len(), "{f}: wide selects every conformance program");
        assert!(has_test(&s, "s12_stdio_clauses") && has_test(&s, "s05_ctype_clauses"), "{f}");
    }
}

/// The independent check of the three constructed cases: every test source that names the
/// module with a plain text search is in the selection.
fn reachers(repo: &Repo, module: &str) -> Vec<(String, String)> {
    // `module::` as a path segment of its own: `niji_locale::` names the crate niji-locale, not `locale::`.
    let pat = format!("{module}::");
    let names = |text: &str| text.match_indices(&pat).any(|(i, _)| !text[..i].chars().next_back().is_some_and(|c| c.is_alphanumeric() || c == '_'));
    repo.targets.iter().filter(|t| names(&t.text)).map(|t| (t.krate.clone(), t.name.clone())).collect()
}

#[test]
fn printf_change_is_a_superset_of_the_tests_that_reach_it() {
    let (repo, s) = sel(&["crates/core/src/printf.rs"]);
    assert!(s.no_escalation());
    for k in reachers(repo, "printf") {
        assert!(s.tests.contains_key(&k), "{k:?} names printf:: but is not selected");
    }
    for t in ["printf_products", "printf_corpus_products", "s12_stdio_clauses", "s12_stdio_symbols", "stdio_products"] {
        assert!(has_test(&s, t), "{t} must be selected");
    }
    for c in ["s12_printf", "s12_symbols_printf", "s12_symbols_printf_chk"] {
        assert!(s.conf.contains_key(c), "{c} must be selected");
    }
    // Narrowing is real: other sections' clause tests and programs are left out.
    assert!(!has_test(&s, "s05_ctype_clauses") && !has_test(&s, "s18_processes_clauses"));
    assert!(!s.conf.contains_key("s18_fork") && !s.conf.contains_key("s22_cancel"));
}

#[test]
fn locale_change_is_a_superset_of_the_tests_that_reach_it() {
    let (repo, s) = sel(&["crates/core/src/locale/mod.rs"]);
    assert!(s.no_escalation());
    for k in reachers(repo, "locale") {
        assert!(s.tests.contains_key(&k), "{k:?} names locale:: but is not selected");
    }
    for t in ["s07_locale_clauses", "locale_products", "locale_data"] {
        assert!(has_test(&s, t), "{t} must be selected");
    }
    assert!(s.conf.contains_key("s07_strfmon"));
}

#[test]
fn csys_change_is_full() {
    let (_, s) = sel(&["csys/src/machine/x.S"]);
    // FULL runs everything; the only targets named are the start-up layout tests and the image-wide tests (rule 9:
    // csys is in libc.a).
    assert!(!s.no_escalation() && s.tests.keys().all(|(k, t)| LAYOUT_TESTS.iter().chain(IMAGE_WIDE_TESTS).any(|x| *x == (k.as_str(), t.as_str()))), "{s:?}");
}

#[test]
fn csys_assembly_selects_the_users_of_its_symbols() {
    // restorer.S defines only `niji_` symbols, used by a plain function of sys.rs. (scan.S,
    // the earlier example, defines the C symbol `memchr` since MEMCHR-2: it escalates.)
    let (repo, s) = sel(&["csys/src/machine/restorer.S"]);
    assert!(s.no_escalation(), "{:?}", s.full);
    assert!(s.clippy.contains_key(CSYS_CRATE));
    assert!(s.notes.iter().any(|n| n.contains("crates/boundary/src/sys.rs")), "{:?}", s.notes);
    // Independent check: every test that names one of its symbols is selected.
    let syms = repo.csys["csys/src/machine/restorer.S"].symbols.clone().unwrap_or_default();
    assert!(syms.iter().any(|x| x == "niji_machine_restorer"), "{syms:?}");
    for t in repo.targets.iter().filter(|t| syms.iter().any(|x| t.text.contains(x.as_str()))) {
        assert!(s.tests.contains_key(&(t.krate.clone(), t.name.clone())), "{}::{} names a restorer.S symbol", t.krate, t.name);
    }
    // A trait method that uses a symbol escalates (cpuid.S: `Machine::cpuid` in sys.rs).
    let (_, s) = sel(&["csys/src/machine/cpuid.S"]);
    assert!(s.full.iter().any(|r| r.contains("trait method")), "{s:?}");
    // XTASK-PRECHECK-SKIP-ASM-AFFECTED: in the direct tier each rule maps its file (`select` above keeps the wide
    // rules, which still escalate).
    let d = |f: &str| select_tier(repo, &[f.to_string()], Tier::Direct);
    // A trait method's module as if it changed (sys.rs).
    let c = d("csys/src/machine/cpuid.S");
    assert!(c.no_escalation() && c.notes.iter().any(|n| n.contains("trait method") && n.contains("sys.rs")), "{:?} {:?}", c.train, c.notes);
    // An unlisted export: the targets naming it and those of its spec section.
    let sj = d("csys/src/machine/setjmp.S");
    assert!(sj.no_escalation() && sj.tests.values().any(|r| r.contains("names exported `")) && sj.tests.values().any(|r| r.contains("(spec/symbols.tsv)")), "{:?}", sj.train);
    // points.S's `niji_machine_aio_used` is declared, not used, by `extern unsigned char ...;` in niji_csys.h.
    let p = d("csys/src/machine/points.S");
    assert!(p.no_escalation(), "{:?}", p.train);
    // A symbol an xtask step names: that command, with the products.
    let b = d("csys/src/machine/barrier.S");
    assert!(b.no_escalation() && b.xtask_cmds.contains("native") && b.example_steps, "{:?}", b.train);
    // Linked into ld.so and used by no source, or used only by the loader: the loader targets.
    for f in ["csys/src/machine/ld_names.S", "csys/src/machine/tool.S"] {
        let l = d(f);
        assert!(l.no_escalation() && l.tests.keys().any(|(k, n)| k == "niji-ld" && n == "dlopen"), "{f}: {:?}", l.train);
    }
    // Unreadable: FULL stays (the train's), plus the targets naming its `niji_` names.
    let tl = d("csys/src/machine/tlsdesc.S");
    assert!(!tl.no_escalation() && tl.tests.values().any(|r| r.contains("tlsdesc.S: the test names")), "{:?}", tl.tests);
    // A start object: the targets naming it, no conformance program (they link niji-crt1.o alone); the owner
    // shims (libc.so.6): every conformance program too; the wide rules still escalate.
    let g = d("csys/start/gcrt1.S");
    assert!(g.no_escalation() && g.conf.is_empty() && g.tests.values().any(|r| r.contains("names `gcrt1`")), "{:?}", g.train);
    let c = d("csys/start/crti.S");
    assert!(c.no_escalation() && c.conf.is_empty() && c.tests.keys().any(|(k, n)| k == crate::products_area::PACKAGE && n == "crt_products"), "{:?}", c.tests);
    let o = d("csys/owner/owner.S");
    assert!(o.no_escalation() && o.conf.len() == repo.conf.len(), "{:?}", o.train);
    assert!(!sel(&["csys/start/gcrt1.S"]).1.no_escalation(), "the wide rules still escalate a start object");
}

#[test]
fn function_spans_and_traits() {
    let src = "pub fn a() {\n    ffi::niji_x();\n}\n\nfn b(\n    v: u8,\n) -> u8 {\n    a();\n    v\n}\n\nfn c() {}\n\nimpl Machine for Sys {\n    fn m(&self) {\n        b(1);\n    }\n}\n";
    let w = ["niji_x".to_string()];
    assert_eq!(affected_fns(src, &w), Some(BTreeSet::from(["a".to_string(), "b".to_string(), "m".to_string()])));
    assert!(in_trait(src, "m") && !in_trait(src, "a") && !in_trait(src, "b"));
    // Outside every function, or a C entry point: unsure.
    assert_eq!(affected_fns("static P: fn() = niji_x;\n", &w), None);
    assert_eq!(affected_fns("#[unsafe(no_mangle)]\npub extern \"C\" fn e() {\n    niji_x();\n}\n", &w), None);
    assert_eq!(affected_fns("fn e() {\n    niji_x();\n}\nexport!(e);\n", &w), None);
}

#[test]
fn csys_falls_back_to_full_when_unsure() {
    for f in [
        "csys/src/machine/setjmp.S",   // defines setjmp (exported C ABI)
        "csys/src/machine/scan.S",       // defines memchr (exported C ABI, MEMCHR-2)
        "csys/src/machine/entry.S",    // defines _start
        "csys/src/machine/new_file.S", // not in the tree
        "csys/src/sys/lock.c",         // generated
        "csys/src/adapter/va.c",       // C: not read statically
        "csys/include/niji_csys.h",  // a header (no .changed.hdr diff in the unit tests' repo: not mappable)
        "csys/syscalls.tsv",           // a generator input
    ] {
        let (_, s) = sel(&[f]);
        assert!(!s.no_escalation(), "{f} must escalate to full: {s:?}");
    }
    // TOOLS-21: in the DIRECT tier a listed machine export selects its fixed machine tests, not FULL; an unlisted
    // export (setjmp, getcontext, _start) stays FULL; --tier full is FULL. CSYS-MAP-2: read against a fixture whose
    // listed files export exactly `FIXTURE_EXPORTS`, not the live exports, so a branch that adds an export cannot
    // break this test; `machine_exports_check` (`cargo xtask static`) holds the live tree to the map.
    let fx = machine_fixture(&[]);
    let t = |f: &str, tr: Tier| select_tier(&fx, &[f.to_string()], tr);
    // GATE-MATH-SHARD: a direct-tier selection of scan.S or fold.S takes about 20 s in the
    // debug build (it follows every user of their symbols), and this test asked for the same
    // two selections six times (390 s on a loaded CI host). Each is computed once, the two
    // side by side; every check below reads the same selections as before.
    let (scan, fold) = std::thread::scope(|sc| {
        let scan = sc.spawn(|| t("csys/src/machine/scan.S", Tier::Direct));
        let fold = t("csys/src/machine/fold.S", Tier::Direct);
        (scan.join().expect("scan.S selection"), fold)
    });
    let direct = |f: &str| if f.ends_with("scan.S") { &scan } else { &fold };
    for f in ["csys/src/machine/scan.S", "csys/src/machine/fold.S"] {
        let d = direct(f);
        assert!(d.no_escalation(), "{f}: a listed export must not escalate in the direct tier: {:?}", d.full);
        assert!(has_test(d, "machine_scanners") && has_test(d, "s04_strings_symbols"), "{f}: {:?}", d.tests);
        assert!(!t(f, Tier::Full).no_escalation(), "{f}: --tier full stays FULL");
    }
    assert!(has_test(&fold, "small_copy"));
    // CSYS-MAP-4: the scanner race tests run when the scanners they call (memchr, strcmp in scan.S; memcmp in fold.S) change.
    for f in ["csys/src/machine/scan.S", "csys/src/machine/fold.S"] {
        assert!(has_test(direct(f), "scanner_races"), "{f}: scanner_races must be selected in the direct tier");
    }
    // fold.S defines `niji_machine_chr_limit`, read by scan.S: the sibling is mapped as if it changed (direct tier).
    let d = &fold;
    assert!(d.notes.iter().any(|n| n.contains("mapped as if it changed") && n.contains("scan.S")), "{:?}", d.notes);
    // XTASK-PRECHECK-SKIP-ASM-AFFECTED: setjmp.S's unlisted exports now map through their namers and spec section.
    for f in ["csys/src/machine/context.S", "csys/src/machine/entry.S"] {
        assert!(!t(f, Tier::Direct).no_escalation(), "{f}: an unreadable file must stay FULL in the direct tier");
    }
    // The fixture is consistent with the map (each listed export mapped to existing targets that name it).
    assert_eq!(machine_exports_problems(&fx), None);
    // An export the map lacks: the direct tier escalates (safe), and the static check names the symbol and the fix.
    let fx = machine_fixture(&["zz_unlisted_export"]);
    assert!(!select_tier(&fx, &["csys/src/machine/scan.S".to_string()], Tier::Direct).no_escalation());
    let p = machine_exports_problems(&fx).unwrap_or_default();
    assert!(p.len() == 1 && p[0].contains("`zz_unlisted_export`") && p[0].contains("add (\"scan.S\", \"zz_unlisted_export\""), "{p:?}");
}

#[test]
fn layout_manifest_names_select_the_layout_check() {
    // Trace: no spec clause (test-harness tooling; LAYOUT-MANIFEST-2, D-X.48).
    // The layout manifest and its checker name scan.S symbols (`libc.a:niji_machine_rawmemchr_entry`): in the
    // direct tier that selects `cargo xtask layout-check` on fresh products, not FULL. Read against the CSYS-MAP-2
    // fixture with one reference from each consumer added, so a manifest edit cannot break this test.
    // The live manifest is scanned: each csys symbol it names has a reference from it.
    let live = repo();
    let manifest = read(&root().join(LAYOUT_CONSUMERS[0]));
    let syms: BTreeSet<&str> = live.csys.values().filter_map(|c| c.symbols.as_ref()).flatten().map(String::as_str).collect();
    let named: Vec<&str> = manifest.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).filter(|w| syms.contains(w)).collect();
    assert!(!named.is_empty(), "{} names no csys symbol (its section-offset rows name scan.S entries)", LAYOUT_CONSUMERS[0]);
    for w in &named {
        assert!(live.csys_refs.get(*w).is_some_and(|v| v.iter().any(|r| r.file == LAYOUT_CONSUMERS[0])), "`{w}`: no reference from {}", LAYOUT_CONSUMERS[0]);
    }
    let mut fx = machine_fixture(&[]);
    let s = fx.csys["csys/src/machine/scan.S"].symbols.as_ref().and_then(|v| v.iter().find(|s| s.starts_with("niji_")).cloned()).expect("a niji_ symbol of scan.S");
    for c in LAYOUT_CONSUMERS {
        fx.csys_refs.entry(s.clone()).or_default().push(SymRef { file: c.to_string(), decl: false });
    }
    let d = select_tier(&fx, &["csys/src/machine/scan.S".to_string()], Tier::Direct);
    assert!(d.no_escalation(), "a layout-manifest name must not escalate: {:?}", d.full);
    assert!(d.xtask_cmds.contains(LAYOUT_CHECK), "{:?}", d.xtask_cmds);
    assert!(d.notes.iter().any(|n| n.contains("layout contracts") && LAYOUT_CONSUMERS.iter().all(|c| n.contains(c))), "{:?}", d.notes);
    assert!(has_test(&d, "machine_scanners"), "the listed export's tests are still selected: {:?}", d.tests);
    // The layout check reads the products, so they are built first.
    assert!(needs_products(&fx, &Selection { xtask_cmds: BTreeSet::from([LAYOUT_CHECK.to_string()]), ..Selection::default() }));
    assert!(!needs_products(&fx, &Selection::default()));
    // Any other non-Rust file naming the symbol is still an unknown consumer: FULL.
    fx.csys_refs.entry(s).or_default().push(SymRef { file: "tools/unknown.txt".into(), decl: false });
    let u = select_tier(&fx, &["csys/src/machine/scan.S".to_string()], Tier::Direct);
    assert!(u.train.iter().any(|w| w.contains("tools/unknown.txt")), "{:?}", u.train);
}

/// CSYS-MAP-2 fixture: the exported (non-`niji_`) symbols of the listed machine files, fixed; scan.S gets `extra` too.
const FIXTURE_EXPORTS: &[(&str, &[&str])] = &[
    ("fold.S", &["memmove", "memcpy", "mempcpy", "__mempcpy", "memset", "memcmp", "bcmp", "__memcmpeq"]),
    ("scan.S", &["memchr"]),
];

/// The live repository with the listed machine files' exports replaced by `FIXTURE_EXPORTS` (their `niji_`
/// symbols, which tie the files to their Rust users and to each other, stay live).
fn machine_fixture(extra: &[&str]) -> Repo {
    let mut r = Repo { hdr_diff: None, xtask_diff: None, entry_diff: None, ..Repo::load(&root()) };
    for (file, exports) in FIXTURE_EXPORTS {
        let c = r.csys.get_mut(&format!("csys/src/machine/{file}")).expect("listed machine file");
        let mut syms: Vec<String> = c.symbols.take().expect("readable").into_iter().filter(|s| s.starts_with("niji_")).collect();
        syms.extend(exports.iter().map(|s| s.to_string()));
        if *file == "scan.S" {
            syms.extend(extra.iter().map(|s| s.to_string()));
        }
        c.symbols = Some(syms);
    }
    r
}

#[test]
fn csys_symbol_reading() {
    assert_eq!(csys_symbols("a.S", "\t.globl niji_a, niji_b\n\t.weak w\nniji_c:\n.Llocal:\n\tret\n"), Some(vec!["niji_a".into(), "niji_b".into(), "niji_c".into(), "w".into()]));
    assert_eq!(csys_symbols("a.S", "#include \"x.h\"\n\t.globl niji_a\n"), None);
    assert_eq!(csys_symbols("a.S", ".macro M\n.endm\n"), Some(vec![]));
    assert_eq!(csys_symbols("a.S", ".macro M b\n.Lx\\@:\n\tjmp niji_y+\\b\n.endm\n#define SLOT 4032\nniji_z:\n"), Some(vec!["niji_z".into()]));
    assert_eq!(csys_symbols("a.S", ".macro M\n\t.globl niji_a\n.endm\n"), None);
    assert_eq!(csys_symbols("a.S", ".macro M\nniji_a:\n.endm\n"), None);
    assert_eq!(csys_symbols("a.S", "#define memset niji_a\n"), None);
    assert_eq!(csys_symbols("a.S", "#define SLOT(x) x\n"), None);
    // TOOLS-9: a one-line .symver alias maps to the alias and the exported name; a malformed one stays unmappable.
    assert_eq!(
        csys_symbols("a.S", "\t.globl niji_x_alias\nniji_x_alias:\n\tjmp niji_x@PLT\n\t.symver niji_x_alias, stime@GLIBC_2.2.5\n"),
        Some(vec!["niji_x_alias".into(), "stime".into()])
    );
    assert_eq!(csys_symbols("a.S", "\t.symver a, b@@V\n"), Some(vec!["a".into(), "b".into()]));
    assert_eq!(csys_symbols("a.S", "\t.symver a\n"), None);
    assert_eq!(csys_symbols("a.S", "\t.symver a, b\n"), None);
    assert_eq!(csys_symbols("a.c", "long niji_a(void) { return 0; }\n"), None);
    let syms = SymSet::new(std::collections::HashSet::from(["niji_a", "x"]));
    let mut out = BTreeMap::new();
    sym_refs("x.rs", "    pub(crate) safe fn niji_a(s: *const u8) -> usize;\n    /// As `niji_a`\n    let n = ffi::niji_a(p);\n", &syms, &mut out);
    let r = &out["niji_a"];
    assert_eq!(r.iter().map(|r| r.decl).collect::<Vec<_>>(), [true, false], "a declaration, a comment (skipped), a use");
    // AFFECTED-SELECTION-FOLLOWUPS: the prefilter (first byte, length) keeps every symbol and drops words that share
    // only one of the two with a symbol (`niji_b`, `y`) or neither (`a`, ``).
    assert!(syms.contains("niji_a") && syms.contains("x"));
    assert!(!syms.contains("niji_b") && !syms.contains("y") && !syms.contains("xx") && !syms.contains("niji_aa") && !syms.contains("a") && !syms.contains(""));
    let long = "n".repeat(130);
    let longs = SymSet::new(std::collections::HashSet::from([long.as_str()]));
    assert!(longs.contains(&long) && !longs.contains(&"n".repeat(140)), "a symbol of 127 bytes or more is found; another long word is hashed, not matched");
}

#[test]
fn csys_crate_compiles_csys() {
    assert!(read(&root().join("crates/boundary/build.rs")).contains("csys"));
    assert!(repo().crates.iter().any(|c| c.name == CSYS_CRATE && c.dir == "crates/boundary"));
}

#[test]
fn an_audit_module_selects_its_checks_not_full() {
    let (_, s) = sel(&["xtask/src/policy.rs"]);
    assert!(s.no_escalation() && s.xtask_tests && s.clippy.contains_key("xtask") && s.tests.is_empty() && s.conf.is_empty(), "{s:?}");
    let (_, s) = sel(&["xtask/src/symgap.rs"]);
    assert!(s.no_escalation() && s.xtask_cmds.contains("symgap"));
    for f in ["xtask/src/so.rs", "xtask/src/spec.rs", "xtask/src/compat.rs", "xtask/src/main.rs"] {
        assert!(!sel(&[f]).1.no_escalation(), "{f} must escalate to full");
    }
}

#[test]
fn a_bin_only_package_runs_its_unit_tests_through_its_bins() {
    // no spec clause: XTASK-AFFECTED-XTASK-TESTS (D-X.41). xtask has no library target, so `--lib` fails the build;
    // a library crate keeps `--lib`. xtask is reached through `wide` of a crate it depends on (niji-ld).
    let r = repo();
    assert_eq!(unit_tests_flag(r, "xtask"), "--bins");
    assert_eq!(unit_tests_flag(r, "niji"), "--lib");
    assert_eq!(unit_tests_flag(r, "niji-ld"), "--lib");
    let mut s = Selection::default();
    s.wide(r, "niji-ld", "probe");
    assert!(s.libs.contains_key("xtask"), "xtask depends on niji-ld: {:?}", s.libs.keys());
}

const MODULE: &str = "fn run() {\n    work();\n}\n\n#[cfg(test)]\nmod tests {\n    use super::*;\n\n    #[test]\n    fn t() {\n        run();\n    }\n}\n";

fn diff_of(file: &str, hunks: &str) -> String {
    format!("diff --git a/{file} b/{file}\nindex 1111111..2222222 100644\n--- a/{file}\n+++ b/{file}\n{hunks}")
}

#[test]
fn a_change_inside_the_test_module_is_test_code() {
    // no spec clause: D-X.41. MODULE's test body is lines 7..=12; changed lines there (or a deletion between two of
    // them) touch test code only.
    let f = "xtask/src/x.rs";
    assert_eq!(test_module_interior(MODULE), Some((7, 12)));
    assert!(test_module_change(&diff_of(f, "@@ -10,0 +11 @@ fn t() {\n+        run();\n"), f, MODULE));
    assert!(test_module_change(&diff_of(f, "@@ -9,2 +9,2 @@\n-    #[test]\n-    fn u() {\n+    #[test]\n+    fn t() {\n"), f, MODULE));
    assert!(test_module_change(&diff_of(f, "@@ -11 +10,0 @@\n-        gone();\n"), f, MODULE));
    assert!(test_module_change(&diff_of(f, "@@ -6,0 +7 @@\n+    use std::fs;\n"), f, MODULE));
}

#[test]
fn a_change_outside_the_test_module_stays_full() {
    // no spec clause: D-X.41. Executed code, the module's boundaries, a column-0 line, a new or renamed file, a
    // second section, no diff for the file, or a file without a trailing test module: not test-only.
    let f = "xtask/src/x.rs";
    let no = |d: &str, text: &str| assert!(!test_module_change(d, f, text), "{d}");
    no(&diff_of(f, "@@ -2 +2 @@\n-    work();\n+    other();\n"), MODULE);
    no(&diff_of(f, "@@ -2 +2 @@\n-    work();\n+    other();\n@@ -11 +11 @@\n-        run();\n+        run2();\n"), MODULE);
    no(&diff_of(f, "@@ -5 +5 @@\n-#[cfg(not(test))]\n+#[cfg(test)]\n"), MODULE);
    no(&diff_of(f, "@@ -13 +13 @@\n-}\n+}\n"), MODULE);
    no(&diff_of(f, "@@ -10,0 +11 @@\n+}\n"), MODULE);
    // A removed column-0 line `--- x` inside a hunk is a body line, not a header to skip.
    no(&diff_of(f, "@@ -11 +10,0 @@\n---- x\n"), MODULE);
    no(&format!("diff --git a/{f} b/{f}\nnew file mode 100644\n--- /dev/null\n+++ b/{f}\n@@ -0,0 +11 @@\n+        run();\n"), MODULE);
    no(&diff_of("xtask/src/y.rs", "@@ -10,0 +11 @@\n+        run();\n"), MODULE);
    no(&format!("{}\n{}", diff_of(f, "@@ -10,0 +11 @@\n+        run();"), diff_of(f, "@@ -2 +2 @@\n-    a();\n+    b();\n")), MODULE);
    no(&diff_of(f, "@@ -10,0 +11 @@\n+        run();\n"), &format!("{MODULE}fn after() {{}}\n"));
    no(&diff_of(f, "@@ -10,0 +11 @@\n+        run();\n"), "fn run() {}\n");
    no(&diff_of(f, ""), MODULE);
}

#[test]
fn xtask_test_code_selects_the_xtask_tests_and_static_not_full() {
    // no spec clause: D-X.41. xtask/tests/ always; a source only with a diff confined to its test module (the
    // real file and its own text); without a diff, or for executed code, FULL as before. --tier full stays FULL.
    let (_, s) = sel(&["xtask/tests/affected_mode.rs"]);
    assert!(s.no_escalation() && s.xtask_tests && s.xtask_cmds.contains("static") && s.clippy.contains_key("xtask") && s.tests.is_empty() && s.conf.is_empty() && s.libs.is_empty(), "{s:?}");
    assert!(!select_tier(repo(), &["xtask/tests/affected_mode.rs".to_string()], Tier::Full).no_escalation());
    let f = "xtask/src/compat.rs";
    let text = &repo().xtask_texts.iter().find(|(p, _)| p == f).expect("compat.rs").1;
    let (lo, hi) = test_module_interior(text).expect("compat.rs ends with its test module");
    let mut r = Repo { hdr_diff: None, xtask_diff: None, entry_diff: None, ..Repo::load(&root()) };
    // An out-of-line test module (`so.rs`: `#[cfg(test)] mod tests;`) is test code with or without a diff; its
    // parent and a sibling part are not.
    for t in [Tier::Direct, Tier::Wide] {
        let s = select_tier(&r, &["xtask/src/so/tests.rs".to_string()], t);
        assert!(s.no_escalation() && s.xtask_tests && s.xtask_cmds.contains("static"), "{t:?}: {s:?}");
        for g in ["xtask/src/so.rs", "xtask/src/so/ld.rs"] {
            assert!(!select_tier(&r, &[g.to_string()], t).no_escalation(), "{t:?}: {g} must stay FULL");
        }
    }
    let texts = |p: &str| vec![("xtask/src/m.rs".to_string(), p.to_string())];
    assert!(test_module_file(&texts("use x;\n#[cfg(test)]\nmod tests;\n"), "xtask/src/m/tests.rs"));
    for p in ["mod tests;\n", "#[cfg(test)]\nmod tests;\npub(super) mod tests;\n", "#[cfg(test)]\n    mod tests;\n", "#[cfg(test)]\nmod other;\n"] {
        assert!(!test_module_file(&texts(p), "xtask/src/m/tests.rs"), "{p:?}");
    }
    assert!(!test_module_file(&texts("#[cfg(test)]\nmod tests;\n"), "xtask/src/n/tests.rs"), "another file's declaration");
    assert!(!select_tier(&r, &[f.to_string()], Tier::Direct).no_escalation(), "no diff: FULL");
    r.xtask_diff = Some(diff_of(f, &format!("@@ -{lo},0 +{} @@\n+        let _ = 1;\n", lo + 1)));
    let s = select_tier(&r, &[f.to_string()], Tier::Direct);
    assert!(s.no_escalation() && s.xtask_tests && s.xtask_cmds.contains("static"), "{s:?}");
    assert!(!select_tier(&r, &[f.to_string()], Tier::Full).no_escalation(), "--tier full stays FULL");
    r.xtask_diff = Some(diff_of(f, &format!("@@ -{},0 +{} @@\n+        let _ = 1;\n", lo - 3, lo - 2)));
    assert!(!select_tier(&r, &[f.to_string()], Tier::Direct).no_escalation(), "executed code: FULL");
    assert!(hi > lo);
}

#[test]
fn a_plants_change_selects_exactly_the_xtask_tests_and_clippy() {
    // no spec clause: ruling #2993, plants.rs is a leaf like the audit modules, not FULL.
    let (_, s) = sel(&["xtask/src/plants.rs"]);
    assert!(s.no_escalation(), "plants.rs must not escalate to FULL: {s:?}");
    assert!(s.xtask_tests && s.xtask_cmds.is_empty() && s.tests.is_empty() && s.conf.is_empty(), "{s:?}");
    assert!(s.clippy.len() == 1 && s.clippy.contains_key("xtask"), "only the xtask clippy: {s:?}");
}

#[test]
fn audit_modules_are_leaves() {
    let audit: Vec<&str> = XTASK_AUDITS.iter().map(|(m, _)| *m).collect();
    let mut files = Vec::new();
    files_under(&root().join("xtask/src"), &["rs"], &mut files);
    for p in files {
        let rel = p.strip_prefix(root()).unwrap_or(&p).to_string_lossy().replace('\\', "/");
        if rel == "xtask/src/main.rs" || xtask_module(&rel) == Some("affected") || audit.iter().any(|m| in_xtask_file(m, &rel)) {
            continue;
        }
        let text = read(&p);
        for m in &audit {
            let stem = m.trim_start_matches("xtask/src/").trim_end_matches(".rs");
            assert!(!text.contains(&format!("{stem}::")), "{rel} uses the audit module {stem}: it is no longer a leaf, take it out of XTASK_AUDITS");
        }
    }
}

#[test]
fn a_long_sweep_registration_selects_the_xtask_checks_not_full() {
    // no spec clause: XTASK-AFFECTED-LONGSWEEPS (#5145). A diff touching only the long-sweep table runs the xtask
    // unit tests (the table's own tests), its clippy and `cargo xtask static` (the long-sweeps check against the
    // tests of the workspace), and selects no product test and no FULL.
    for f in ["xtask/src/longsweeps.rs", "xtask/src/float_casts.rs"] {
        let (_, s) = sel(&[f]);
        assert!(s.no_escalation(), "{f} escalated to FULL: {:?}", s.full);
        assert!(s.xtask_tests && s.xtask_cmds.contains("static") && s.tests.is_empty() && s.conf.is_empty(), "{f}: {s:?}");
        assert!(s.clippy.len() == 1 && s.clippy.contains_key("xtask"), "{f}: only the xtask clippy: {s:?}");
    }
}

#[test]
fn a_records_only_change_selects_the_xtask_checks_not_full() {
    // no spec clause: XTASK-AFFECTED-XTASK (#4684). The records tool builds no product and runs no suite: the
    // xtask unit tests, the xtask clippy and `cargo xtask static` (records, records-gen, register, ...) cover it.
    for f in ["xtask/src/records/mod.rs", "xtask/src/records/check.rs", "xtask/src/kernel_index.rs", "xtask/src/bench.rs"] {
        let (_, s) = sel(&[f]);
        assert!(s.no_escalation(), "{f} is an xtask tool module off the product path, not FULL: {:?}", s.full);
        assert!(s.xtask_tests && s.xtask_cmds.contains("static") && s.tests.is_empty() && s.conf.is_empty(), "{f}: {s:?}");
        assert!(s.clippy.len() == 1 && s.clippy.contains_key("xtask"), "{f}: only the xtask clippy: {s:?}");
    }
    // `--tier full` still means everything.
    assert!(!select_tier(repo(), &["xtask/src/records/mod.rs".to_string()], Tier::Full).no_escalation());
}

#[test]
fn a_product_build_path_change_still_selects_full() {
    // no spec clause: XTASK-AFFECTED-XTASK. The product build, its image tools, the generators, the test runners and
    // the dispatcher can change any product or test outcome.
    for f in ["xtask/src/so.rs", "xtask/src/hottext.rs", "xtask/src/coldbss.rs", "xtask/src/layout.rs", "xtask/src/compat.rs", "xtask/src/unicode.rs", "xtask/src/math.rs", "xtask/src/nextest.rs", "xtask/src/spec.rs", "xtask/src/headers.rs", "xtask/src/main.rs", "xtask/src/labnames.rs", "xtask/src/new_module.rs", "xtask/Cargo.toml"] {
        assert!(!sel(&[f]).1.no_escalation(), "{f} takes part in building or checking the products: FULL");
    }
}

#[test]
fn a_hottext_change_selects_the_layout_tests() {
    // no spec clause: XTASK-AFFECTED-XTASK, XTASK-AFFECTED-LAYOUT. hottext.rs groups libc.a's hot text: the
    // start-up layout tests measure it (and the change stays FULL: the products change).
    let (_, s) = sel(&["xtask/src/hottext.rs"]);
    for (k, t) in LAYOUT_TESTS {
        assert!(s.tests.contains_key(&(k.to_string(), t.to_string())), "hottext.rs must select {k}/{t}: {:?}", s.tests.keys().collect::<Vec<_>>());
    }
    assert!(!s.no_escalation());
}

/// Does xtask source `text` name module `m` (`m::` after `crate::`, `super::` or a non-path character, or `m`
/// inside a `crate::{...}` import)? `niji_ld::arch::` is another crate's module, not xtask's `arch`.
fn names_xtask_module(text: &str, m: &str) -> bool {
    let pat = format!("{m}::");
    let path_use = text.match_indices(&pat).any(|(i, _)| {
        let before = &text[..i];
        before.ends_with("crate::") || before.ends_with("super::") || !before.chars().next_back().is_some_and(|c| c.is_alphanumeric() || c == '_' || c == ':')
    });
    let import = text.split("crate::{").skip(1).any(|g| g.split('}').next().unwrap_or_default().split(|c: char| !(c.is_alphanumeric() || c == '_')).any(|w| w == m));
    path_use || import
}

#[test]
fn tool_modules_stay_off_the_product_path() {
    // no spec clause: XTASK-AFFECTED-XTASK. A module of XTASK_TOOLS is named only by main.rs, this command, other
    // tool or audit modules, or an XTASK_TOOL_USES row; and the full gate's steps call it only where
    // `cargo xtask static` calls it too.
    let audits: Vec<&str> = XTASK_AUDITS.iter().filter_map(|(p, _)| xtask_module(p)).collect();
    let tools: Vec<&str> = XTASK_TOOLS.iter().map(|(m, _)| *m).collect();
    let mut files = Vec::new();
    files_under(&root().join("xtask/src"), &["rs"], &mut files);
    let files: Vec<(String, String)> = files.iter().map(|p| (p.strip_prefix(root()).unwrap_or(p).to_string_lossy().replace('\\', "/"), read(p))).collect();
    for m in &tools {
        assert!(files.iter().any(|(r, _)| xtask_module(r) == Some(*m)), "XTASK_TOOLS names {m}, which has no source under xtask/src");
        for (rel, text) in &files {
            let user = xtask_module(rel).unwrap_or_default();
            if user == *m || user == "main" || user == "affected" || tools.contains(&user) || audits.contains(&user) || !names_xtask_module(text, m) {
                continue;
            }
            assert!(XTASK_TOOL_USES.iter().any(|(u, t, _)| *u == user && t == m), "{rel} names the tool module {m}: it is on the product path now; take {m} out of XTASK_TOOLS or, if the use is a check of `cargo xtask static` or `cargo xtask precheck` only, add an XTASK_TOOL_USES row");
        }
    }
    let main = read(&root().join("xtask/src/main.rs"));
    let body = |name: &str| ["\nfn ", "\npub(crate) fn "].iter().find_map(|p| main.split(&format!("{p}{name}(")).nth(1)).and_then(|b| b.split("\n}\n").next()).unwrap_or_default().to_string();
    // The gate's steps: test_steps and the cheap steps it runs through `cheap_step`; static's checks: what
    // `static_checks` runs and each module's `STATIC_CHECKS` list, as `<module>:: <entries>`.
    let lists: String = files.iter().filter_map(|(r, t)| Some(format!(" {}:: {}", xtask_module(r)?, t.split("STATIC_CHECKS: &[").nth(1)?.split("\n];").next()?))).collect();
    let (steps, checks) = (body("test_steps") + &body("gate_step") + &body("cheap_step"), body("static_checks") + &lists);
    assert!(steps.contains("so::run_so") && steps.contains("fuzz::check") && names_xtask_module(&checks, "records"), "main.rs's test_steps / gate_step / cheap_step / static_checks or the modules' STATIC_CHECKS not found");
    for m in &tools {
        assert!(!names_xtask_module(&steps, m) || names_xtask_module(&checks, m), "the full gate's steps call the tool module {m}, which `cargo xtask static` does not: take it out of XTASK_TOOLS");
    }
    // The rows of XTASK_TOOL_USES are real uses (a stale row would hide a later one).
    for (u, t, _) in XTASK_TOOL_USES {
        assert!(files.iter().any(|(r, text)| xtask_module(r) == Some(*u) && names_xtask_module(text, t)), "XTASK_TOOL_USES: {u} no longer names {t}: remove the row");
    }
}

#[test]
fn step_modules_reach_only_their_steps() {
    // no spec clause: D-X.262. A leaf module of XTASK_TRAIN is named only by main.rs (a dispatch arm, its own
    // cheap_step arms or its own gate step in test_steps or gate_step), this command, a tool or audit module, a leaf
    // row whose steps it lists too, or an XTASK_STEP_USES row; so a change to it can change no step but the ones its
    // row selects.
    let audits: Vec<&str> = XTASK_AUDITS.iter().filter_map(|(p, _)| xtask_module(p)).collect();
    let tools: Vec<&str> = XTASK_TOOLS.iter().map(|(m, _)| *m).collect();
    let mut files = Vec::new();
    files_under(&root().join("xtask/src"), &["rs"], &mut files);
    let files: Vec<(String, String)> = files.iter().map(|p| (p.strip_prefix(root()).unwrap_or(p).to_string_lossy().replace('\\', "/"), read(p))).collect();
    let main = read(&root().join("xtask/src/main.rs"));
    let body = |name: &str| ["\nfn ", "\npub(crate) fn "].iter().find_map(|p| main.split(&format!("{p}{name}(")).nth(1)).and_then(|b| b.split("\n}\n").next()).unwrap_or_default().to_string();
    let (steps, cheap) = (body("test_steps") + &body("gate_step"), body("cheap_step"));
    assert!(steps.contains("so::run_so") && cheap.contains("csys::run"), "main.rs's test_steps / gate_step / cheap_step not found");
    let leaves: Vec<&XtaskRow> = XTASK_TRAIN.iter().filter(|r| r.leaf).collect();
    for s in &leaves {
        let m = s.module;
        // main.rs's gate steps name the module only in the step its row selects.
        for l in steps.lines().filter(|l| names_xtask_module(l, m)) {
            // A step times itself by its name: `t.time("<c>", ..)`, or in gate_step the arm `"<c>" => t.time(name, ..)`.
            let own = |c: &&str| l.contains(&format!("t.time(\"{c}\"")) || l.trim_start().starts_with(&format!("\"{c}\" =>"));
            assert!(s.cmds.iter().any(own), "main.rs test_steps / gate_step runs {m} outside its row's commands: {l}");
        }
        for l in cheap.lines().filter(|l| names_xtask_module(l, m)) {
            assert!(s.checks.iter().any(|c| l.trim_start().starts_with(&format!("\"{c}\" =>"))), "main.rs cheap_step runs {m} outside its row's checks: {l}");
        }
        for (rel, text) in &files {
            let user = xtask_module(rel).unwrap_or_default();
            if user == m || user == "main" || user == "affected" || tools.contains(&user) || audits.contains(&user) || !names_xtask_module(text, m) {
                continue;
            }
            if let Some(u) = leaves.iter().find(|u| u.module == user) {
                assert!(u.checks.iter().all(|c| s.checks.contains(c)) && u.cmds.iter().all(|c| s.cmds.contains(c)), "{rel} names the step module {m}: {m}'s row must list {user}'s steps too");
                continue;
            }
            assert!(XTASK_STEP_USES.iter().any(|(u, t, _)| *u == user && *t == m), "{rel} names the step module {m}: its change can reach that module's steps; clear {m}'s leaf flag in XTASK_TRAIN or, if the use runs only {m}'s own steps, add an XTASK_STEP_USES row");
        }
    }
    for (u, t, _) in XTASK_STEP_USES {
        assert!(files.iter().any(|(r, text)| xtask_module(r) == Some(*u) && names_xtask_module(text, t)), "XTASK_STEP_USES: {u} no longer names {t}: remove the row");
    }
}

#[test]
fn an_xtask_step_module_selects_its_steps_not_full() {
    // no spec clause: D-X.262. Each leaf row's module selects its checks (prechecks), its commands, the xtask unit
    // tests, clippy and static, in every tier but full; shared xtask code still escalates and its bounded set has its
    // row's steps too.
    for s in XTASK_TRAIN.iter().filter(|r| r.leaf) {
        let f = format!("xtask/src/{}.rs", s.module);
        for t in [Tier::Direct, Tier::Wide] {
            let x = tier(&[f.as_str()], t);
            assert!(x.no_escalation() && x.xtask_tests && x.clippy.contains_key("xtask") && x.xtask_cmds.contains("static"), "{f} ({t:?}): {x:?}");
            assert!(s.checks.iter().all(|c| x.gen_prechecks.contains(*c)) && s.cmds.iter().all(|c| x.xtask_cmds.contains(*c)), "{f} ({t:?}): its steps: {x:?}");
        }
        assert!(!tier(&[f.as_str()], Tier::Full).full.is_empty());
    }
    assert!(tier(&["xtask/src/rust_dylib.rs"], Tier::Direct).example_steps, "the rust-dylib step runs on the products");
    for f in ["xtask/src/main.rs", "xtask/src/so.rs", "xtask/src/nextest.rs", "xtask/src/headers.rs"] {
        assert!(!tier(&[f], Tier::Direct).no_escalation(), "{f} is shared or product code: FULL (the train's)");
    }
    let x = tier(&["xtask/src/math.rs"], Tier::Direct);
    assert!(["math-gen-check", "remez-check", "tables-check"].iter().all(|c| x.gen_prechecks.contains(*c)), "the bounded set of a non-leaf row has its checks: {x:?}");
    assert!(tier(&["xtask/src/native_examples.rs"], Tier::Direct).xtask_cmds.contains("native"), "the bounded set of a non-leaf row has its commands");
}

#[test]
fn xtask_train_rows_are_live() {
    // no spec clause: D-X.262. XTASK_TRAIN is the one table from an xtask module to its steps: each row names a real
    // module, once, and is reached: a leaf row's module classifies as a step module, any other row's escalates (so the
    // per-fix tier's bounded set reads it). A module of XTASK_TOOLS or XTASK_AUDITS never gets that far: its row would
    // be dead.
    let mut files = Vec::new();
    files_under(&root().join("xtask/src"), &["rs"], &mut files);
    let rels: Vec<String> = files.iter().map(|p| p.strip_prefix(root()).unwrap_or(p).to_string_lossy().replace('\\', "/")).collect();
    let mut seen = BTreeSet::new();
    for r in XTASK_TRAIN {
        let m = r.module;
        assert!(seen.insert(m), "XTASK_TRAIN names {m} twice");
        let f = rels.iter().find(|p| xtask_module(p) == Some(m) && (p.ends_with(&format!("/{m}.rs")) || p.ends_with("/mod.rs"))).unwrap_or_else(|| panic!("XTASK_TRAIN names {m}, which has no source under xtask/src"));
        let class = classify(f);
        if r.leaf {
            assert!(matches!(class, Some(Class::XtaskStep)), "XTASK_TRAIN {m}: a leaf row, but {f} does not classify as a step module");
        } else {
            assert!(matches!(class, Some(Class::Full(_))), "XTASK_TRAIN {m}: {f} does not escalate, so no gate reads its row (a tool, audit or other class): remove the row or make it a leaf");
        }
    }
}

#[test]
fn a_conformance_header_selects_its_includers() {
    let (repo, s) = sel(&["conformance/c/not_included.h"]);
    assert!(s.no_escalation() && s.conf.len() == repo.conf.len(), "a header nobody includes by name: every program");
    assert!(!sel(&["conformance/c/sub/x.h"]).1.no_escalation());
}

#[test]
fn only_mode_selects_exactly_the_named_binaries() {
    let repo = repo();
    let s = select_only(repo, "s12_stdio_clauses,conformance:s12_printf,lib:niji-math").unwrap_or_else(|e| panic!("{e}"));
    assert!(s.only && s.no_escalation() && s.tests.len() == 1 && has_test(&s, "s12_stdio_clauses"));
    assert!(s.conf.len() == 1 && s.conf.contains_key("s12_printf") && s.libs.len() == 1 && s.clippy.is_empty());
    let krate = &s.tests.keys().next().map(|(c, _)| c.clone()).unwrap_or_default();
    assert!(select_only(repo, &format!("{krate}::s12_stdio_clauses")).is_ok());
    for bad in ["no_such_target", "conformance:no_such", "lib:no-such", "", "niji-kernel::s12_stdio_clauses"] {
        assert!(select_only(repo, bad).is_err(), "{bad}");
    }
}

fn tier(files: &[&str], t: Tier) -> Selection {
    select_tier(repo(), &files.iter().map(|s| s.to_string()).collect::<Vec<_>>(), t)
}

// XTASK-PLANTS-TRACKED-COPY red-before-green: legacy::intl has no section and no `posix/sNN` one-hop user (its users
// are boundary::catalog and boundary::data); the gettext entries of posix/s07_locale name boundary::catalog. The
// products test diffing the catalogs names no module, only §7.7/§7.8. Before: not selected for an intl.rs change.
#[test]
fn direct_tier_selects_the_products_tests_of_the_c_entries_a_helper_reaches() {
    let repo = repo();
    let t = repo.targets.iter().find(|t| t.name == "catalogs_products").unwrap_or_else(|| panic!("catalogs_products"));
    assert!(t.products && t.sections.contains(&7), "catalogs_products diffs the products and carries §7");
    let d = tier(&["crates/legacy/src/intl.rs"], Tier::Direct);
    assert!(d.no_escalation() && d.direct, "{:?}", d.full);
    let k = (t.krate.clone(), t.name.clone());
    assert!(d.tests.contains_key(&k), "intl.rs must select catalogs_products: {:?}", d.tests.keys().collect::<Vec<_>>());
    assert!(d.tests[&k].contains("C entry the change reaches"), "{}", d.tests[&k]);
    let w = tier(&["crates/legacy/src/intl.rs"], Tier::Wide);
    assert!(d.tests.keys().all(|k| w.tests.contains_key(k)), "direct stays inside wide");
}

// GATE-TIER-2 red-before-green: a conformance program is C, so no module name reaches it; it is reached through the
// entry points it calls. s12_printf calls `printf`/`snprintf` (csys -> `niji_vfprintf4` etc., whose bodies name
// boundary::printf, a one-hop user of core::printf). Before: 0 conformance programs for a core printf change.
#[test]
fn direct_tier_reaches_conformance_programs_through_their_entry_points() {
    let repo = repo();
    assert!(repo.conf.iter().any(|c| c.name == "s12_printf" && c.calls.contains("printf")), "s12_printf calls printf");
    let d = tier(&["crates/core/src/printf.rs"], Tier::Direct);
    assert!(d.no_escalation() && d.conf.contains_key("s12_printf"), "{:?}", d.conf.keys().collect::<Vec<_>>());
    assert!(d.conf["s12_printf"].contains("calls `"), "{}", d.conf["s12_printf"]);
    // Only programs calling an entry that reaches the change: one calling no stdio entry is not selected.
    let w = tier(&["crates/core/src/printf.rs"], Tier::Wide);
    assert!(d.conf.keys().all(|c| repo.conf.iter().any(|x| x.name == *c && !x.calls.is_empty())), "every selected program calls an entry");
    assert!(d.conf.len() < repo.conf.len(), "direct {} of {} programs (wide {})", d.conf.len(), repo.conf.len(), w.conf.len());
    // A program reached through an entry shares the entry module's section: s00_errno's `fclose` does not pull it in.
    let s = tier(&["crates/boundary/src/stdio.rs"], Tier::Direct);
    for (c, why) in s.conf.iter().filter(|(_, w)| w.contains("calls `")) {
        let secs = &repo.conf.iter().find(|x| x.name == *c).unwrap_or_else(|| panic!("{c}")).sections;
        assert!(secs.contains(&12), "{c} selected through an entry of another section: {why}");
    }
}

// GATE-TIER-2 red-before-green: a module re-exported at its crate root resolves to the modules naming the
// re-exported items (`niji_kernel::Errno`), so it stays direct. Before: wide (every dependent crate).
#[test]
fn direct_tier_resolves_re_exports_to_their_users() {
    let repo = repo();
    let kernel = repo.crates.iter().find(|c| c.dir == "crates/kernel").map(|c| c.name.clone()).unwrap_or_default();
    let root = repo.nodes.iter().find(|n| n.root && n.krate == kernel).unwrap_or_else(|| panic!("kernel root"));
    assert!(root.reexports.iter().any(|st| st.contains("errno") && st.contains("Errno") && !st.contains("*")), "kernel re-exports errno::Errno");
    let d = tier(&["crates/kernel/src/errno.rs"], Tier::Direct);
    assert!(d.no_escalation() && d.wide_crates.is_empty(), "stays direct: wide {:?}", d.wide_crates);
    // Library modules import `niji_kernel::errno::Errno`; test targets name the re-export (`niji_kernel::Errno`).
    let via_item: Vec<&Target> = repo.targets.iter().filter(|t| t.krate != kernel && t.refs.contains(&(Some(kernel.clone()), "Errno".to_string()))).collect();
    assert!(!via_item.is_empty(), "some test target names the re-exported `Errno`");
    for t in via_item {
        assert!(d.tests.contains_key(&(t.krate.clone(), t.name.clone())), "{}::{} names {kernel}::Errno but is not selected", t.krate, t.name);
    }
    assert!(d.tests.len() < tier(&["crates/kernel/src/errno.rs"], Tier::Wide).tests.len());
}

// GATE-TIER: the direct tier keeps every target that names the changed module, and is narrower than wide.
#[test]
fn direct_tier_keeps_the_namers_and_is_narrower_than_wide() {
    let repo = repo();
    for (f, m) in [("crates/core/src/printf.rs", "printf"), ("crates/core/src/locale/mod.rs", "locale")] {
        let (d, w) = (tier(&[f], Tier::Direct), tier(&[f], Tier::Wide));
        assert!(d.no_escalation() && d.direct, "{f}: {:?}", d.full);
        for k in reachers(repo, m) {
            assert!(d.tests.contains_key(&k), "{f}: {k:?} names {m}:: but is not in the direct tier");
        }
        assert!(d.tests.keys().all(|k| w.tests.contains_key(k)), "{f}: direct must be inside wide");
        assert!(d.tests.len() < w.tests.len(), "{f}: direct {} vs wide {} targets", d.tests.len(), w.tests.len());
        assert!(d.libs.contains_key("niji"), "{f}: the owning crate's unit tests");
    }
    let d = tier(&["crates/core/src/printf.rs"], Tier::Direct);
    assert!(has_test(&d, "printf_products") && !has_test(&d, "s18_processes_clauses"), "{:?}", d.tests.keys());
}

// GATE-TIER red-before-green: the one-hop users are followed. Some target names a one-hop user of
// core::printf (not the module itself) and is selected only through it; dropping the users fails here.
#[test]
fn direct_tier_follows_one_hop_users() {
    let repo = repo();
    let d = tier(&["crates/core/src/printf.rs"], Tier::Direct);
    let users: Vec<&Node> = repo.nodes.iter().filter(|n| d.modules.contains(&(n.krate.clone(), n.name.clone())) && !(n.krate == "niji" && n.name == "printf")).collect();
    assert!(!users.is_empty(), "core::printf has one-hop users");
    // Some change in core selects a target through the name of a one-hop user (not the changed module).
    let mut via_user = Vec::new();
    for n in repo.nodes.iter().filter(|n| n.krate == "niji" && !n.root) {
        let f = format!("crates/core/src/{}.rs", n.name);
        let s = tier(&[f.as_str()], Tier::Direct);
        via_user.extend(s.tests.iter().filter(|(_, why)| why.contains("names `") && !why.contains(&format!("names `{}`", n.name))).map(|(k, _)| (n.name.clone(), k.clone())));
    }
    assert!(!via_user.is_empty(), "no target is ever selected through a one-hop user");
    // Not transitive: a user of a user is not a module of the selection unless it names printf itself.
    let w = tier(&["crates/core/src/printf.rs"], Tier::Wide);
    assert!(d.modules.len() < w.modules.len(), "direct {} vs wide {} modules", d.modules.len(), w.modules.len());
}

// GATE-TIER: the tier does not touch the escalations (GATE-DEV-NO-FULL: the direct tier hands them to the train),
// and `full` is everything.
#[test]
fn direct_tier_keeps_the_full_escalations_and_root_files_stay_wide() {
    for f in ["csys/src/x.c", "crates/abi/src/lib.rs", "Cargo.toml", "crates/boundary/build.rs", "xtask/src/main.rs", "spec/clauses.tsv", "include/niji/native.h", "crates/libc-so/src/lib.rs"] {
        assert!(!tier(&[f], Tier::Direct).no_escalation(), "{f} must still escalate (to the train) in the direct tier");
    }
    assert!(!tier(&["docs/x.md"], Tier::Full).no_escalation(), "--tier full escalates");
    let (repo, d) = (repo(), tier(&["crates/core/src/lib.rs"], Tier::Direct));
    assert_eq!(d.conf.len(), repo.conf.len(), "a crate root is still wide");
    let d = tier(&["crates/products/tests/text/printf_products.rs"], Tier::Direct);
    assert!(d.tests.len() == 1 && has_test(&d, "printf_products"), "a test file selects its target");
}

// PRODUCTS-AREA-BINARIES (D-X.218): the modules of an area binary are selected one by one, as their targets were.
#[test]
fn an_area_module_selects_its_own_test_set_only() {
    // no spec clause: test tooling (PRODUCTS-AREA-BINARIES), not libc behaviour.
    let pkg = crate::products_area::PACKAGE;
    for t in [Tier::Direct, Tier::Wide] {
        let d = tier(&["crates/products/tests/text/getopt_products.rs"], t);
        let tests: Vec<_> = d.tests.keys().cloned().collect();
        assert_eq!(tests, [(pkg.to_string(), "getopt_products".to_string())], "{t:?}: one module, not its area");
    }
}

#[test]
fn an_area_root_selects_every_module_of_its_area() {
    // no spec clause: test tooling (PRODUCTS-AREA-BINARIES).
    let d = tier(&["crates/products/tests/text/main.rs"], Tier::Direct);
    let mut got: Vec<&str> = d.tests.keys().map(|(_, t)| t.as_str()).collect();
    got.sort_unstable();
    let mut want = crate::products_area::modules_of("text").to_vec();
    want.sort_unstable();
    assert_eq!(got, want);
    assert!(d.tests.keys().all(|(c, _)| c == crate::products_area::PACKAGE), "{:?}", d.tests.keys());
    // By the area rule, not by the fallback for an unknown file (the whole package, which one area cannot tell apart).
    assert!(d.tests.values().all(|why| why.contains("the area binary's root declares the module")), "{:?}", d.tests);
}

#[test]
fn an_oracle_program_selects_the_area_module_that_runs_it_by_path() {
    // no spec clause: test tooling (PRODUCTS-AREA-BINARIES).
    let d = tier(&["crates/core/tests/oracle/getopt_diff.c"], Tier::Direct);
    let pkg: Vec<&str> = d.tests.keys().filter(|(c, _)| c == crate::products_area::PACKAGE).map(|(_, t)| t.as_str()).collect();
    assert_eq!(pkg, ["getopt_products"], "{:?}", d.tests.keys());
    let d = tier(&["crates/core/tests/support/oracle.rs"], Tier::Direct);
    assert!(crate::products_area::modules_of("text").iter().filter(|m| !m.contains("corpus")).all(|m| has_test(&d, m)), "every module including the helper: {:?}", d.tests.keys());
}

#[test]
fn a_step_over_area_modules_keeps_only_them() {
    // no spec clause: test tooling (PRODUCTS-AREA-BINARIES).
    let keep = ["getopt_products".to_string()];
    assert_eq!(with_modules(Vec::new(), true, Some(&keep)), ["-E", "test(/^getopt_products::/)"]);
    assert_eq!(with_modules(vec!["-E".into(), "not (x)".into()], true, Some(&keep)), ["-E", "(not (x)) & (test(/^getopt_products::/))"]);
    assert_eq!(with_modules(Vec::new(), false, Some(&keep)), ["--", "getopt_products::"]);
    assert_eq!(with_modules(vec!["-E".into(), "y".into()], true, None), ["-E", "y"]);
    let id = "niji-products::text getopt_products::getopt_equals_the_reference";
    assert!(matches!(FailedId::parse(id), FailedId::Target(c, t) if c == crate::products_area::PACKAGE && t == "getopt_products"));
}

// GATE-DEV-NO-FULL: in the per-fix tiers an escalated file of every class selects its bounded set, prints the
// train's line where the FULL line was, runs every cheap FULL step and `static`, and never runs FULL.
#[test]
fn per_fix_tiers_leave_full_to_the_train_with_a_bounded_set_per_class() {
    // Trace: no spec clause (test-harness tooling; GATE-DEV-NO-FULL).
    let repo = repo();
    let cases = [
        ("xtask/src/main.rs", TrainClass::Xtask),
        ("xtask/src/so.rs", TrainClass::Xtask),
        ("xtask/src/headers.rs", TrainClass::Xtask),
        ("xtask/src/native_examples.rs", TrainClass::Xtask),
        ("csys/src/x.c", TrainClass::Image),
        ("crates/abi/src/lib.rs", TrainClass::Image),
        ("crates/libc-so/src/lib.rs", TrainClass::Image),
        ("spec/clauses.tsv", TrainClass::Generated),
        ("include/niji/native.h", TrainClass::Generated),
        ("Cargo.toml", TrainClass::Config),
        ("crates/boundary/build.rs", TrainClass::Config),
        ("nowhere/x.txt", TrainClass::Unknown),
    ];
    for (f, class) in cases {
        assert_eq!(TrainClass::of(f), class, "{f}");
        for t in [Tier::Direct, Tier::Wide] {
            let s = tier(&[f], t);
            assert!(s.full.is_empty(), "{f} ({t:?}) must not run FULL: {:?}", s.full);
            assert!(!s.train.is_empty() && s.train.iter().all(|r| r.starts_with(&format!("{f}: "))), "{f} ({t:?}): {:?}", s.train);
            let lines = train_lines(&s);
            assert!(lines.iter().all(|l| l.starts_with(&format!("FULL: the train's ({f}: ")) && l.ends_with(')')), "{lines:?}");
            assert_eq!(prechecks(&s), crate::precheck::CHEAP_STEPS, "{f} ({t:?}): every cheap FULL step first");
            assert!(s.xtask_cmds.contains("static") && s.notes.iter().any(|n| n.starts_with(&format!("{f}: {class:?} bounded set"))), "{f}: {s:?}");
            // Bounded: never every conformance program through the class's own set (a crate root may go wide).
            if !f.ends_with("lib.rs") {
                assert!(s.conf.len() < repo.conf.len(), "{f} ({t:?}): every conformance program is not bounded");
            }
        }
        // `--tier full` (CI's landing gate) and the bench-rows view keep the escalation FULL.
        let full = tier(&[f], Tier::Full);
        assert!(!full.full.is_empty() && full.train.is_empty(), "{f}: --tier full is unchanged");
        assert!(!select_opts(repo, &[f.to_string()], true).full.is_empty(), "{f}: bench-rows still sees FULL");
    }
    let has_lib = |s: &Selection, c: &str| s.libs.contains_key(c);
    let layout = |s: &Selection| LAYOUT_TESTS.iter().all(|(k, t)| has_test(s, t) && repo.targets.iter().any(|x| x.krate == *k && x.name == *t));
    // xtask code: its unit tests and clippy; an image tool its command and the start-up layout tests on products;
    // a generator its check; an example driver its example step on products.
    let s = tier(&["xtask/src/main.rs"], Tier::Direct);
    assert!(s.xtask_tests && s.clippy.contains_key("xtask") && s.tests.is_empty() && s.libs.is_empty(), "{s:?}");
    let s = tier(&["xtask/src/so.rs"], Tier::Direct);
    assert!(s.xtask_cmds.contains(LAYOUT_CHECK) && layout(&s) && needs_products(repo, &s), "{s:?}");
    assert!(tier(&["xtask/src/headers.rs"], Tier::Direct).gen_prechecks.contains("headers-gen-check"));
    let s = tier(&["xtask/src/native_examples.rs"], Tier::Direct);
    assert!(s.xtask_cmds.contains("native") && s.example_steps && needs_products(repo, &s), "{s:?}");
    // The image's bottom layers: products with the layout tests, k5, the owner and its one-hop dependents.
    for (f, owner) in [("csys/src/x.c", CSYS_CRATE.to_string()), ("crates/abi/src/lib.rs", repo.crate_of("crates/abi/src/lib.rs").unwrap().name.clone())] {
        let s = tier(&[f], Tier::Direct);
        let hop: Vec<&Crate> = repo.crates.iter().filter(|c| c.deps.contains(&owner)).collect();
        assert!(!hop.is_empty(), "{owner} has dependents");
        assert!(s.k5 && layout(&s) && needs_products(repo, &s) && has_lib(&s, &owner) && s.clippy.contains_key(&owner) && hop.iter().all(|c| has_lib(&s, &c.name)), "{f}: {s:?}");
    }
    // A generated table: the code that reads it, nothing wide.
    let s = tier(&["spec/clauses.tsv"], Tier::Direct);
    let readers: Vec<&Target> = repo.targets.iter().filter(|t| names_path(&t.text, "spec/clauses.tsv")).collect();
    assert!(readers.iter().all(|t| s.tests.contains_key(&(t.krate.clone(), t.name.clone()))) && s.wide_crates.is_empty(), "{s:?}");
    // Build configuration: clippy; a crate's own manifest or build script its tests.
    assert!(tier(&["Cargo.toml"], Tier::Direct).clippy.contains_key("workspace"));
    let s = tier(&["crates/boundary/build.rs"], Tier::Direct);
    assert!(has_lib(&s, "niji-boundary") && repo.targets.iter().filter(|t| t.krate == "niji-boundary").all(|t| s.tests.contains_key(&(t.krate.clone(), t.name.clone()))), "{s:?}");
}

// GATE-TIER-3: an rt-internal module reaches its own crate's test targets (REALLOC-GROW-2: a heap.rs plant must run
// niji-rt::heap_and_sync). Every niji-rt target naming an rt module is selected for a change to it.
#[test]
fn direct_tier_selects_the_own_crate_targets_of_an_internal_module() {
    let repo = repo();
    let d = tier(&["crates/rt/src/heap.rs"], Tier::Direct);
    assert!(d.tests.contains_key(&("niji-rt".to_string(), "heap_and_sync".to_string())), "{:?}", d.tests.keys().collect::<Vec<_>>());
    assert!(d.libs.contains_key("niji-rt"));
    for n in repo.nodes.iter().filter(|n| n.krate == "niji-rt" && !n.root) {
        let s = tier(&[format!("crates/rt/src/{}.rs", n.name).as_str()], Tier::Direct);
        for t in repo.targets.iter().filter(|t| t.krate == "niji-rt" && t.refs.contains(&(Some("niji-rt".to_string()), n.name.clone()))) {
            assert!(s.tests.contains_key(&(t.krate.clone(), t.name.clone())), "{} not selected for rt::{}", t.name, n.name);
        }
    }
}

// GATE-TIER-3 red-before-green: one file of `tests/oracle/` selects the targets whose own source names it (or names
// the run script that names it), not every target naming the directory (AIO-510: 48 targets for aio_diff.c).
#[test]
fn direct_tier_maps_a_support_file_to_the_targets_naming_it() {
    let repo = repo();
    let all = repo.targets.iter().filter(|t| (t.krate == "niji" && t.support.contains("oracle")) || (t.krate == crate::products_area::PACKAGE && t.text[..t.own].contains("crates/core/tests/oracle/"))).count();
    let d = tier(&["crates/core/tests/oracle/aio_diff.c"], Tier::Direct);
    assert!(d.tests.contains_key(&(crate::products_area::PACKAGE.to_string(), "aio_products".to_string())), "{:?}", d.tests.keys().collect::<Vec<_>>());
    assert!(d.tests.len() < all, "{} of {all} oracle targets", d.tests.len());
    for (t, why) in &d.tests {
        let tt = repo.targets.iter().find(|x| x.krate == t.0 && x.name == t.1).unwrap_or_else(|| panic!("{t:?}"));
        assert!(tt.text[..tt.own].contains("aio_"), "{t:?} selected without naming the file: {why}");
    }
    // A Rust file of a support directory is not mapped by name (it is reached through `mod`): `support_users`.
    let names = |f: &str| support_namers(repo, "crates/core", "niji", &f.split('/').skip(3).collect::<Vec<_>>(), f);
    assert!(names("crates/core/tests/oracle/x.rs").is_none());
    assert!(names("crates/core/tests/oracle/no_such_file_named.c").is_none(), "an unnamed file keeps the directory rule");
}

// AFFECTED-SELECTION-FOLLOWUPS red-before-green (no spec clause): a Rust file of a support directory selects the
// targets that compile it (`Target::uses`, followed through `#[path]`, `mod` and `include!`), not every target whose
// text names the directory. Before: `support/timeout.rs` selected all 157 core targets (45 compile it, by their
// dep-info) and `helpers/exec_stage.rs` 10 (3 compile it).
#[test]
fn direct_tier_maps_a_support_rust_file_to_the_targets_compiling_it() {
    let repo = repo();
    let core = |dir: &str| repo.targets.iter().filter(|t| t.krate == "niji" && t.support.contains(dir)).collect::<Vec<_>>();
    let own_includes = |t: &Target, f: &str| t.text[..t.own].lines().any(|l| l.trim().starts_with("#[path") && l.contains(f));
    for (f, dir) in [("crates/core/tests/support/timeout.rs", "support"), ("crates/core/tests/helpers/exec_stage.rs", "helpers"), ("crates/core/tests/support/contain.rs", "support")] {
        let d = tier(&[f], Tier::Direct);
        let file = f.rsplit('/').next().unwrap_or(f);
        for t in core(dir) {
            let sel = d.tests.contains_key(&("niji".to_string(), t.name.clone()));
            let uses = t.uses.as_ref().is_none_or(|u| u.contains(f));
            assert_eq!(sel, uses, "{f}: niji::{} selected {sel}, compiles it {uses} ({:?})", t.name, t.uses);
            // Its text (references, sections, products) holds only the support files it compiles.
            assert_eq!(t.text.contains(repo.support_texts[f].as_str()), uses, "{f}: niji::{} text holds the file: {}", t.name, !uses);
            if own_includes(t, &format!("{dir}/{file}")) {
                assert!(sel, "{f}: niji::{} includes it with #[path] and is not selected", t.name);
            }
        }
        let own = d.tests.keys().filter(|(k, _)| k == "niji").count();
        assert!(own * 2 < core(dir).len(), "{f}: {own} of {} targets naming `{dir}`", core(dir).len());
    }
    // A test of another crate including a support file by path: niji-math's tests and core's `verdict.rs`.
    let v = tier(&["crates/core/tests/support/verdict.rs"], Tier::Direct);
    let users: Vec<&Target> = repo.targets.iter().filter(|t| t.krate == "niji-math" && t.text[..t.own].contains("core/tests/support/verdict.rs")).collect();
    assert!(!users.is_empty() && users.iter().all(|t| v.tests.contains_key(&(t.krate.clone(), t.name.clone()))), "{:?}", v.tests.keys().filter(|(k, _)| k != "niji").collect::<Vec<_>>());
    // Followed through a support file: `support/oracle.rs` includes `contain.rs`.
    for t in core("support").into_iter().filter(|t| own_includes(t, "support/oracle.rs")) {
        assert!(t.uses.as_ref().is_some_and(|u| u.contains("crates/core/tests/support/contain.rs")), "niji::{}: {:?}", t.name, t.uses);
    }
    let c = ["t/sup/a.rs", "t/sup/b.rs", "t/common/mod.rs", "t/x/b.rs"];
    assert_eq!(support_edges("#[path = \"sup/a.rs\"]\nmod a;\n// see sup/b.rs\nmod common;\n", &c), Some(vec!["t/common/mod.rs", "t/sup/a.rs"]), "a #[path] by file name, a `mod` by module name, no comment");
    assert_eq!(support_edges("let s = include_str!(\"b.rs\");\npub mod q;\n", &c), Some(vec!["t/sup/b.rs", "t/x/b.rs"]), "every file of that name");
    assert_eq!(support_edges("include!(concat!(env!(\"D\"), x));\n", &c), Some(vec![]), "a literal in the line: read as names");
    assert_eq!(support_edges("include!(path!());\n", &c), None, "an include without a literal: cannot be told");
    assert_eq!(support_edges("mod sup;\n", &c), None, "a directory module without mod.rs: cannot be told");
}

// SELECT-CORE-SUPPORT-HELPER red-before-green (no spec clause): a Rust file of a support directory that no target of
// its crate compiles selects none of them (only those whose includes cannot be followed); another crate's tests that
// include it by path still run. Before: `support/verdict.rs` and `support/verdict_programs.rs` (no core target
// compiles either; niji-math's tests include `verdict.rs`) selected all 154 core targets. A target that starts
// compiling the file is selected the day it does; a file not in the tree (deleted, renamed) keeps the directory rule.
#[test]
fn direct_tier_selects_no_core_target_for_a_support_file_none_compiles() {
    let repo = repo();
    let naming = |r: &Repo| r.targets.iter().filter(|t| t.krate == "niji" && t.support.contains("support")).map(|t| t.name.clone()).collect::<BTreeSet<_>>();
    let core = |s: &Selection| s.tests.keys().filter(|(k, _)| k == "niji").map(|(_, n)| n.clone()).collect::<BTreeSet<_>>();
    for f in ["crates/core/tests/support/verdict.rs", "crates/core/tests/support/verdict_programs.rs"] {
        assert!(repo.support_rust.contains(f), "{f}: a support file in the tree");
        let untold: BTreeSet<String> = repo.targets.iter().filter(|t| t.krate == "niji" && t.support.contains("support") && t.uses.as_ref().is_none_or(|u| u.contains(f))).map(|t| t.name.clone()).collect();
        let d = tier(&[f], Tier::Direct);
        assert_eq!(core(&d), untold, "{f}: the core targets selected are those that compile it or cannot be told");
        assert!(untold.len() * 10 < naming(repo).len(), "{f}: {} of {} core targets", untold.len(), naming(repo).len());
    }
    let v = tier(&["crates/core/tests/support/verdict.rs"], Tier::Direct);
    assert!(v.tests.keys().any(|(k, _)| k == "niji-math"), "niji-math's tests including verdict.rs by path: {:?}", v.tests.keys().collect::<Vec<_>>());
    // A new test that starts using the helper: its `uses`, read by `support_edges` from its source, holds the file.
    let f = "crates/core/tests/support/verdict.rs";
    let mut r = Repo { hdr_diff: None, xtask_diff: None, entry_diff: None, ..Repo::load(&root()) };
    let cands: Vec<&str> = r.support_rust.iter().filter(|p| p.starts_with("crates/core/tests/support/")).map(String::as_str).collect();
    let uses = support_edges("#[path = \"support/verdict.rs\"]\nmod verdict;\n", &cands).map(|u| u.into_iter().map(String::from).collect::<BTreeSet<_>>());
    assert_eq!(uses.as_ref().map(|u| u.iter().map(String::as_str).collect::<Vec<_>>()), Some(vec![f]));
    r.targets.push(Target { krate: "niji".into(), name: "new_verdict_user".into(), sections: BTreeSet::new(), refs: BTreeSet::new(), support: BTreeSet::from(["support".to_string()]), products: false, text: String::new(), own: 0, uses, idents: Default::default() });
    let s = select_tier(&r, &[f.to_string()], Tier::Direct);
    assert!(core(&s).contains("new_verdict_user"), "a new user of {f} is selected: {:?}", core(&s));
    assert!(core(&s).len() * 10 < naming(&r).len(), "and only the users: {} of {}", core(&s).len(), naming(&r).len());
    // Not in the tree (deleted or renamed), so a target may still include it by its old path: every target naming
    // the directory.
    r.targets.pop();
    r.support_rust.remove(f);
    assert_eq!(core(&select_tier(&r, &[f.to_string()], Tier::Direct)), naming(&r), "{f} deleted: the directory rule");
}

// GATE-TIER-3 red-before-green: a sectionless core module does not pull in other sections' programs through
// sectionless cross-crate helpers (pattern -> boundary::process -> `_exit` -> s01_abort); printf still reaches s12.
#[test]
fn direct_tier_follows_cross_crate_users_only_into_matching_sections() {
    let d = tier(&["crates/core/src/pattern/mod.rs"], Tier::Direct);
    for p in ["s01_abort", "s01_argp", "s01_cxa_finalize"] {
        assert!(!d.conf.contains_key(p), "{p}: {}", d.conf[p]);
    }
    let p = tier(&["crates/core/src/printf.rs"], Tier::Direct);
    assert!(p.conf.contains_key("s12_printf"), "{:?}", p.conf.keys().collect::<Vec<_>>());
}

// XTASK-AFFECTED-EXAMPLES red-before-green (no spec clause): a crate example that a step of `cargo xtask test`
// builds and runs selects that step's command on fresh products. Before: the native examples escalated to FULL
// and the boundary's `secure_zero_codegen` (built by the native-examples step) selected its crate's clippy only.
#[test]
fn direct_tier_maps_an_example_to_the_step_that_runs_it() {
    for (f, want) in [
        ("crates/native/examples/demo/mod.rs", &["native", "rust-dylib"][..]),
        ("crates/native/examples/native_static.rs", &["native"]),
        ("crates/native/examples/native_dynamic.rs", &["native"]),
        ("crates/native/examples/native_rust_dylib.rs", &["rust-dylib"]),
        ("crates/boundary/examples/secure_zero_codegen.rs", &["native"]),
    ] {
        for t in [Tier::Direct, Tier::Wide] {
            let s = tier(&[f], t);
            let got: BTreeSet<&str> = s.xtask_cmds.iter().map(String::as_str).filter(|c| ["native", "rust-dylib"].contains(c)).collect();
            assert!(s.no_escalation(), "{f} ({t:?}): {:?}", s.full);
            assert_eq!(got, want.iter().copied().collect::<BTreeSet<_>>(), "{f} ({t:?}): {:?}", s.xtask_cmds);
            assert!(needs_products(repo(), &s), "{f} ({t:?}): the example steps link against the products");
        }
    }
}

// XTASK-AFFECTED-EXAMPLES (no spec clause): an example no gate step runs (the bench examples, which `cargo xtask
// bench` builds) keeps its crate's clippy only; a file that belongs to no example cannot be placed (FULL).
#[test]
fn direct_tier_keeps_clippy_only_for_examples_no_gate_step_runs() {
    for f in ["crates/boundary/examples/bench_mem.rs", "crates/boundary/examples/copy_sweep.rs"] {
        let s = tier(&[f], Tier::Direct);
        assert!(s.no_escalation() && s.clippy.contains_key("niji-boundary") && !s.example_steps && !needs_products(repo(), &s), "{f}: {s:?}");
    }
    let s = tier(&["crates/native/examples/no_such_module/x.rs"], Tier::Direct);
    assert!(s.train.iter().any(|w| w.contains("cannot place")), "{:?}", s.train);
}

// XTASK-AFFECTED-EXAMPLES (no spec clause): the steps come from the xtask sources: a module naming the example by
// path, the `cargo xtask test` step calling that module and the command arm running the same function; a step
// with no such arm is FULL, and a module no step calls (a bench runner) selects nothing.
#[test]
fn example_steps_follow_the_xtask_source_that_names_the_example() {
    let mut r = Repo { hdr_diff: None, xtask_diff: None, entry_diff: None, ..Repo::load(&root()) };
    let main = r#"
t.time("demo-run", || demo_runner::go(root))?;
t.time("lonely", || lonely::go(root))?;
    "demo-run" => demo_runner::go(&root),
    "benchy" => benchy::go(&root),
"#;
    r.xtask_texts = vec![
        ("xtask/src/main.rs".to_string(), main.to_string()),
        ("xtask/src/demo_runner.rs".to_string(), r#"const P: &str = "crates/native/examples/native_static.rs";"#.to_string()),
        ("xtask/src/benchy.rs".to_string(), r#"build("native_dynamic")"#.to_string()),
    ];
    let got = example_steps(&r, "crates/native", "crates/native/examples/native_static.rs").expect("placed");
    assert_eq!(got.keys().collect::<Vec<_>>(), ["demo-run"], "{got:?}");
    assert!(example_steps(&r, "crates/native", "crates/native/examples/native_dynamic.rs").expect("placed").is_empty(), "a module off the test steps");
    r.xtask_texts.push(("xtask/src/lonely.rs".to_string(), r#"build("native_dynamic")"#.to_string()));
    let err = example_steps(&r, "crates/native", "crates/native/examples/native_dynamic.rs").expect_err("no command runs the step alone");
    assert!(err.contains("`lonely` step"), "{err}");
}

// GATE-TIER-3b: an oracle diff prints its results: a change to printf's entry (or a module it names) reaches the tests
// whose C support files call it.
#[test]
fn direct_tier_reaches_tests_whose_c_support_files_call_the_entry() {
    for f in ["crates/boundary/src/printf.rs", "crates/boundary/src/posix/s12_stdio.rs"] {
        let d = tier(&[f], Tier::Direct);
        assert!(d.tests.contains_key(&(crate::products_area::PACKAGE.to_string(), "aio_products".to_string())), "{f}: {:?}", d.tests.keys().collect::<Vec<_>>());
    }
}

// GATE-TIER: the replay finds a failure outside the tier and passes one inside it; `--only` records are skipped.
#[test]
fn replay_reports_failures_outside_the_tier() {
    let repo = repo();
    let inside = "LOG a\nFILES crates/core/src/printf.rs\nFAILS FAILED: niji-products::text printf_products::x|STEP FAILED: test -p niji|\n";
    let (out, misses) = replay(repo, inside, Tier::Direct);
    assert_eq!(misses, 0, "{out}");
    let outside = "LOG b\nFILES crates/core/src/printf.rs\nFAILS FAILED: niji-boundary::s18_processes_symbols x|\nLOG c\nFILES \nFAILS FAILED: niji::y z|\n";
    let (out, misses) = replay(repo, outside, Tier::Direct);
    assert_eq!(misses, 1, "{out}");
    assert!(out.contains("MISS niji-boundary::s18_processes_symbols") && out.contains("c: no changed files"), "{out}");
    let (out, misses) = replay(repo, &format!("FLAKE s18_processes_symbols x\n{outside}"), Tier::Direct);
    assert!(misses == 0 && out.contains("1 outside but known flakes"), "{out}");
    let (_, misses) = replay(repo, "LOG d\nFILES Cargo.toml\nFAILS FAILED: niji::anything x|\n", Tier::Direct);
    assert_eq!(misses, 0, "a FULL selection covers everything");
}

#[test]
fn every_posix_module_selects_its_own_section() {
    let repo = repo();
    for n in repo.nodes.iter().filter(|n| n.section.is_some() && !n.name.ends_with("_gen")) {
        let sec = n.section.unwrap_or(0);
        let file = format!("crates/boundary/src/posix/{}.rs", n.name);
        let s = select(repo, std::slice::from_ref(&file));
        let eligible = repo.dependents("niji-boundary");
        assert!(s.no_escalation(), "{file}");
        for c in repo.conf.iter().filter(|c| c.sections.contains(&sec)) {
            assert!(s.conf.contains_key(&c.name), "{file}: {} (section {sec}) not selected", c.name);
        }
        for t in repo.targets.iter().filter(|t| t.sections.contains(&sec) && eligible.contains(&t.krate)) {
            assert!(s.tests.contains_key(&(t.krate.clone(), t.name.clone())), "{file}: {} (section {sec}) not selected", t.name);
        }
    }
}

#[test]
fn section_and_reference_extraction() {
    assert_eq!(sections_of("s12_stdio_clauses", ""), BTreeSet::from([12]));
    assert_eq!(sections_of("printf_products", "//! spec §12.6; D-7.10; s3_2_c_1_x; bars3_2
fn f() {} // §9"), BTreeSet::from([3, 7, 12]));
    let aliases = BTreeMap::from([("niji".to_string(), "niji".to_string()), ("niji_kernel".to_string(), "niji-kernel".to_string())]);
    let r = refs_of("use crate::{printf, fs::{dir}, stream as s};
use niji::{ctype, text::x};
use std::{fmt, mem};
mod hidden;
use niji_kernel::errno::Errno;
fn f() { let x = locale::get(); std::mem::swap(a, b); niji::time::now(); }
// whole::line
fn plain() {}", &aliases);
    let own = |m: &str| (None, m.to_string());
    let of = |c: &str, m: &str| (Some(c.to_string()), m.to_string());
    for want in [own("printf"), own("fs"), own("locale"), of("niji", "ctype"), of("niji", "text"), of("niji", "time"), of("niji-kernel", "errno")] {
        assert!(r.contains(&want), "{want:?} in {r:?}");
    }
    for not in ["hidden", "whole", "plain", "fmt", "mem", "s", "std", "x"] {
        assert!(!r.iter().any(|(_, m)| m == not), "{not} in {r:?}");
    }
}

// AFFECTED-TESTS-ONE-LOAD, D-X.160: `Repo::load` joins the references of closed texts instead of reading the joined text; for
// every pair of these texts that are both closed, the union must be what the joined text gives, and each text that
// a neighbour can change (a `use`, `mod`, `as` or path cut off by its end, a `::` at either end) must not be closed.
// Trace: no spec clause (test-harness tooling; AFFECTED-TESTS-ONE-LOAD, D-X.160).
#[test]
fn closed_texts_join_by_the_union_of_their_references() {
    let aliases = BTreeMap::from([("niji".to_string(), "niji".to_string())]);
    let open = ["use crate::a", "use x::{y", "use a as", "mod", "q::", "::r::s;", "use niji::t::", "f(niji::", "use crate::{", "{ ::"];
    let closed = ["", "// only::comment", "use crate::b;", "c::d();", "niji::e::f();", "mod g;", "h", "use niji::{i, j::k};", "int use; z::w;", "x::y\n", "struct S;\n/* use */ m::n;"];
    for t in open {
        assert!(!refs_closed(t, &aliases).1, "{t:?} was taken as closed");
    }
    for t in closed {
        assert!(refs_closed(t, &aliases).1, "{t:?} was not taken as closed");
    }
    // Cases a cut-off text changes: the union would be wrong for them, which is why they are read whole.
    let joined = |a: &str, b: &str| refs_of(&format!("{a}\n{b}"), &aliases);
    let union = |a: &str, b: &str| refs_of(a, &aliases).into_iter().chain(refs_of(b, &aliases)).collect::<BTreeSet<_>>();
    for (a, b) in [("use crate::a", "b::c;"), ("q::", "r::s;"), ("h", "::r::s;"), ("mod", "c::d();"), ("use a as", "b; c::d();"), ("{ ::", "b::c;")] {
        assert_ne!(joined(a, b), union(a, b), "{a:?} + {b:?}: a case the closed test must keep whole");
    }
    for a in open.iter().chain(&closed) {
        for b in open.iter().chain(&closed) {
            let (ra, ca) = refs_closed(a, &aliases);
            let (rb, cb) = refs_closed(b, &aliases);
            if ca && cb {
                let all: BTreeSet<Ref> = ra.into_iter().chain(rb).collect();
                assert_eq!(all, joined(a, b), "{a:?} + {b:?}: both closed, but the union differs from the joined text");
                assert!(refs_closed(&format!("{a}\n{b}"), &aliases).1, "{a:?} + {b:?}: joined closed texts are closed");
            }
        }
    }
}

// AFFECTED-TESTS-ONE-LOAD, D-X.160: on the tree itself, a target with support directories has the references of its whole
// text (one target per distinct support set, so the check stays cheap; the fragments above cover the rule).
// Trace: no spec clause (test-harness tooling; AFFECTED-TESTS-ONE-LOAD, D-X.160).
#[test]
fn a_target_s_references_are_those_of_its_whole_text() {
    let repo = repo();
    let aliases: BTreeMap<String, String> = repo.crates.iter().map(|c| (c.name.replace('-', "_"), c.name.clone())).collect();
    let mut seen = BTreeSet::new();
    let mut checked = 0;
    for t in repo.targets.iter().filter(|t| !t.support.is_empty()) {
        if seen.insert((t.krate.clone(), t.support.clone())) {
            assert_eq!(t.refs, refs_of(&t.text, &aliases), "{}::{} (support {:?}): references differ from its whole text's", t.krate, t.name, t.support);
            checked += 1;
        }
    }
    assert!(checked >= 2, "only {checked} targets with support directories: the check reads nothing");
}

// AFFECTED-TESTS-ONE-LOAD, D-X.160: a support file that is not closed (a `use` cut off by its end, which the next
// file's tokens end) makes `Repo::load` read the target's whole text, as before: here the joined text names `m`
// and not `z`, while the union of the parts would name `z` and not `m`. No target of the tree has such a part.
// Trace: no spec clause (test-harness tooling; AFFECTED-TESTS-ONE-LOAD, D-X.160).
#[test]
fn a_small_tree_reads_a_cut_off_support_file_whole_and_counts_hubs() {
    let root = std::env::temp_dir().join(format!("xtask-oneload-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    for (f, text) in [
        ("Cargo.toml", "[workspace]\nmembers = [\"crates/a\"]\n"),
        ("crates/a/Cargo.toml", "[package]\nname = \"a\"\n"),
        ("crates/a/src/lib.rs", "pub mod m;\npub mod n;\nmod p;\nmod q;\n"),
        ("crates/a/src/m.rs", "pub fn f() {}\n"),
        ("crates/a/src/n.rs", "pub fn f() {}\n"),
        ("crates/a/src/p.rs", "use crate::m;\npub extern \"C\" fn e() { crate::m::f(); }\n"),
        ("crates/a/src/q.rs", "fn k() { a::n::f(); }\n"),
        ("crates/a/tests/t.rs", "mod sup;\n#[test]\nfn x() {}\n"),
        ("crates/a/tests/sup/one.rs", "pub fn g() {}\nuse crate::m"),
        ("crates/a/tests/sup/two.rs", "z::w;\n"),
    ] {
        let p = root.join(f);
        fs::create_dir_all(p.parent().expect("parent")).expect("mkdir");
        fs::write(&p, text).expect("write");
    }
    let repo = Repo::load(&root);
    let _ = fs::remove_dir_all(&root);
    let t = repo.targets.iter().find(|t| t.name == "t").expect("target t");
    assert_eq!(t.support, BTreeSet::from(["sup".to_string()]), "support of t");
    assert_eq!(t.refs, BTreeSet::from([(None, "m".to_string())]), "t's references are not those of its whole text (the union of its parts names z)");
    // The hub counts (named by a sixth of the nodes or entries): `m` only through `crate::m` (its own crate), `n`
    // only through `a::n`; the one entry, `e`, names `m`.
    let names = |xs: &BTreeSet<usize>| xs.iter().map(|&x| repo.nodes[x].name.clone()).collect::<BTreeSet<_>>();
    assert_eq!(names(&repo.hubs), BTreeSet::from(["m".to_string(), "n".to_string()]), "hubs");
    assert_eq!(names(&repo.entry_hubs), BTreeSet::from(["m".to_string()]), "entry hubs");
}

#[test]
fn summary_matches_the_test_summary_format() {
    let log = "test result: ok. 10 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out; finished in 0.1s\ntest result: FAILED. 3 passed; 2 failed; 0 ignored; 0 measured; 0 filtered out\n---- foo::bar stdout ----\nconformance: 5 passed, 0 failed\n";
    let s = summary(log);
    assert!(s.starts_with("suites: 2 (1 ok, 1 failed); tests: 13 passed, 2 failed, 1 ignored"), "{s}");
    assert!(s.contains("FAILED: foo::bar") && s.contains("conformance: 5 passed"));
}

#[test]
fn summary_keeps_each_errors_location() {
    let log = "error: unused variable: `x`\n  --> crates/core/src/a.rs:3:9\n   |\nerror[E0308]: mismatched types\n   --> crates/core/src/b.rs:7:1\n  --> crates/core/src/c.rs:1:1\nerror: unused variable: `x`\n  --> crates/core/src/d.rs:5:5\nerror: could not compile `niji`\n";
    let s = summary(log);
    assert!(s.contains("error: unused variable: `x` [crates/core/src/a.rs:3:9]\n"), "{s}");
    assert!(s.contains("error[E0308]: mismatched types [crates/core/src/b.rs:7:1]\n"), "{s}");
    assert!(s.contains("error: could not compile `niji`\n") && !s.contains("c.rs") && !s.contains("d.rs"), "{s}");
}

// GATE-VALIDATION-SH-TESTS (no spec clause: gate tooling): every `validation/wl_*.sh` script is either covered by a
// self-test the gate runs or listed with a reason; every path the tables name exists; every self-test a row names
// is one the FULL tier runs, and covers itself.
#[test]
fn every_validation_wl_script_is_mapped() {
    let root = root();
    let mut problems = Vec::new();
    for p in sorted_dir(&root.join("validation")) {
        let name = p.file_name().and_then(|n| n.to_str()).unwrap_or_default();
        if !(name.starts_with("wl_") && name.ends_with(".sh")) {
            continue;
        }
        let rel = format!("validation/{name}");
        let covered = validation_self_tests(&rel).is_some();
        let listed = VALIDATION_UNCOVERED.iter().any(|(s, _)| *s == rel);
        if covered == listed {
            problems.push(format!("{rel}: {}", if covered { "in both VALIDATION_COVERED and VALIDATION_UNCOVERED" } else { "no covering self-test and no VALIDATION_UNCOVERED row" }));
        }
    }
    let named = VALIDATION_COVERED.iter().flat_map(|(s, ts)| std::iter::once(*s).chain(ts.iter().copied())).chain(VALIDATION_UNCOVERED.iter().map(|(s, _)| *s)).chain(VALIDATION_SELF_TESTS.iter().copied());
    for s in named {
        if !root.join(s).is_file() {
            problems.push(format!("{s}: named in the validation tables but missing"));
        }
    }
    for (s, ts) in VALIDATION_COVERED {
        for t in ts.iter().filter(|t| !VALIDATION_SELF_TESTS.contains(t)) {
            problems.push(format!("{s}: self-test {t} is not in VALIDATION_SELF_TESTS"));
        }
    }
    for t in VALIDATION_SELF_TESTS {
        if !validation_self_tests(t).is_some_and(|ts| ts.contains(t)) {
            problems.push(format!("{t}: a self-test that does not select itself"));
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

// GATE-VALIDATION-SH-TESTS red-before-green: a change to the workload syscall verdict selected nothing (a
// `Nothing` note); it now selects its three self-tests, in the direct tier, without escalating to FULL. An
// uncovered validation script and a Rust source select no self-test.
#[test]
fn validation_script_changes_select_their_self_tests() {
    let d = tier(&["validation/wl_syscls.sh"], Tier::Direct);
    assert!(d.no_escalation(), "{:?}", d.full);
    assert_eq!(d.scripts.keys().map(String::as_str).collect::<Vec<_>>(), [VALIDATION_MTMEM_TEST, VALIDATION_RUN_TEST, VALIDATION_STATS_TEST]);
    assert!(d.tests.is_empty() && d.conf.is_empty() && !d.xtask_tests, "only the self-tests: {d:?}");
    let r = tier(&["validation/wl_run.sh"], Tier::Direct);
    assert_eq!(r.scripts.keys().map(String::as_str).collect::<Vec<_>>(), [VALIDATION_RUN_TEST]);
    for unrelated in ["validation/wl_gate.sh", "validation/README.md", "crates/core/src/lib.rs"] {
        assert!(tier(&[unrelated], Tier::Direct).scripts.is_empty(), "{unrelated} must select no validation self-test");
    }
}

// XTASK-AFFECTED-REVERSE ------------------------------------------------------------------------------------------

fn branches(bs: &[(&str, &[&str])]) -> Vec<(String, Vec<String>)> {
    bs.iter().map(|(n, fs)| (n.to_string(), fs.iter().map(|f| f.to_string()).collect())).collect()
}

fn hit_names(a: &Attribution) -> Vec<&str> {
    a.hits.iter().map(|h| h.branch.as_str()).collect()
}

fn ids(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

#[test]
fn reverse_attributes_a_test_to_the_one_branch_that_selects_it() {
    // Trace: no spec clause (test-harness tooling; XTASK-AFFECTED-REVERSE).
    let bs = branches(&[("docs", &["docs/x.md"]), ("printf", &["docs/y.md", "crates/core/src/printf.rs"])]);
    let (atts, full) = reverse(repo(), &ids(&["niji-products::text printf_products::x"]), &bs, Tier::Direct);
    assert_eq!(full, [false, false]);
    assert_eq!(hit_names(&atts[0]), ["printf"]);
    assert_eq!(atts[0].kind, "target");
    let h = &atts[0].hits[0];
    assert!(!h.full && h.reasons.len() == 1, "{h:?}");
    assert!(h.reasons[0].0 == "crates/core/src/printf.rs" && !h.reasons[0].1.is_empty() && !h.reasons[0].2, "{h:?}");
    let s = reverse_summary(Tier::Direct, &bs, &full, &atts);
    assert!(s.contains("niji-products::text printf_products::x: printf (high: crates/core/src/printf.rs)"), "{s}");
}

#[test]
fn reverse_reports_every_branch_that_selects_the_test() {
    // Trace: no spec clause (test-harness tooling; XTASK-AFFECTED-REVERSE).
    let bs = branches(&[("a", &["crates/boundary/src/printf.rs"]), ("b", &["crates/boundary/src/posix/s12_stdio.rs"])]);
    let (atts, _) = reverse(repo(), &ids(&["FAILED: niji-products::runtime aio_products::t"]), &bs, Tier::Direct);
    assert_eq!(hit_names(&atts[0]), ["a", "b"], "{atts:?}");
    assert!(atts[0].hits.iter().all(|h| !h.full && h.reasons.len() == 1), "{atts:?}");
}

#[test]
fn reverse_reports_a_test_no_branch_selects() {
    // Trace: no spec clause (test-harness tooling; XTASK-AFFECTED-REVERSE).
    let bs = branches(&[("a", &["crates/core/src/printf.rs"]), ("d", &["docs/x.md"])]);
    let (atts, full) = reverse(repo(), &ids(&["niji-boundary::s18_processes_symbols x"]), &bs, Tier::Direct);
    assert!(atts[0].hits.is_empty(), "{atts:?}");
    let j = reverse_json(Tier::Direct, &bs, &full, &atts);
    assert!(j.contains("\"branches\":[]") && j.contains("\"unattributed\":[\"niji-boundary::s18_processes_symbols x\"]"), "{j}");
    assert!(reverse_summary(Tier::Direct, &bs, &full, &atts).contains("s18_processes_symbols x: no branch selects it"));
}

#[test]
fn reverse_flags_full_escalation_as_low_confidence() {
    // Trace: no spec clause (test-harness tooling; XTASK-AFFECTED-REVERSE).
    let bs = branches(&[("cargo", &["Cargo.toml"]), ("printf", &["crates/core/src/printf.rs"]), ("mixed", &["Cargo.toml", "crates/core/src/printf.rs"])]);
    let (atts, full) = reverse(repo(), &ids(&["niji-products::text printf_products::x", "niji-boundary::s18_processes_symbols x"]), &bs, Tier::Direct);
    assert_eq!(full, [true, false, true]);
    assert_eq!(hit_names(&atts[0]), ["cargo", "printf", "mixed"]);
    let [cargo, printf, mixed] = &atts[0].hits[..] else { panic!("{atts:?}") };
    assert!(cargo.full && cargo.reasons.len() == 1 && cargo.reasons[0].2 && cargo.reasons[0].1.starts_with("FULL: Cargo.toml"), "{cargo:?}");
    assert!(!printf.full, "{printf:?}");
    // A specific reason next to an escalation: high confidence, both reasons kept.
    assert!(!mixed.full && mixed.reasons.len() == 2 && mixed.reasons.iter().filter(|r| r.2).count() == 1, "{mixed:?}");
    // A test only the FULL escalations reach: every claim is low confidence.
    assert_eq!(hit_names(&atts[1]), ["cargo", "mixed"]);
    assert!(atts[1].hits.iter().all(|h| h.full), "{atts:?}");
    let j = reverse_json(Tier::Direct, &bs, &full, &atts);
    assert!(j.starts_with("{\"version\":1,\"tier\":\"direct\",\"branches\":[{\"name\":\"cargo\",\"files\":1,\"full\":true},"), "{j}");
    assert!(j.contains("{\"branch\":\"cargo\",\"confidence\":\"low\",\"full\":true,\"reasons\":[{\"file\":\"Cargo.toml\",\"rule\":\"FULL: Cargo.toml"), "{j}");
    assert!(j.contains("\"unattributed\":[]"), "{j}");
    let s = reverse_summary(Tier::Direct, &bs, &full, &atts);
    assert!(s.contains("escalating to FULL (select everything, low confidence): cargo, mixed") && s.contains("cargo (low: FULL)"), "{s}");
}

/// The test oracle: membership read straight from the forward selection's maps (what `run_selection` runs).
fn forward_runs(sel: &Selection, id: &str) -> bool {
    if !sel.full.is_empty() {
        return true;
    }
    if let Some(n) = id.strip_prefix("conformance:") {
        return sel.conf.contains_key(n);
    }
    let bin = id.split(' ').next().unwrap_or_default();
    if bin.starts_with("xtask") {
        return sel.xtask_tests || sel.xtask_narrowed();
    }
    match bin.split_once("::") {
        Some((c, t)) => sel.tests.contains_key(&(c.to_string(), t.to_string())),
        None => sel.libs.contains_key(bin),
    }
}

// Forward and reverse agree: over several file sets, a one-branch reverse attributes a test exactly when the forward
// selection of that set runs it, and each claim is explained by a single file (the rules are per file).
#[test]
fn reverse_agrees_with_forward_over_file_sets() {
    // Trace: no spec clause (test-harness tooling; XTASK-AFFECTED-REVERSE).
    let r = repo();
    let conf = format!("conformance/c/{}.c", r.conf.first().map(|c| c.name.as_str()).unwrap_or("x"));
    let sets: Vec<Vec<&str>> = vec![
        vec!["crates/core/src/printf.rs"],
        vec!["crates/boundary/src/printf.rs", "docs/x.md"],
        vec!["crates/boundary/src/posix/s12_stdio.rs", "crates/core/src/printf.rs"],
        vec![conf.as_str()],
        vec!["xtask/src/policy.rs"],
        vec!["docs/x.md"],
        vec!["Cargo.toml"],
    ];
    // GATE-DEV-NO-FULL: attribution keeps an escalation FULL, so the oracle reads the selection before the train.
    let forward: Vec<Selection> = sets.iter().map(|s| select_with(r, &s.iter().map(|f| f.to_string()).collect::<Vec<_>>(), false, Tier::Direct, false)).collect();
    let mut cands: BTreeSet<String> = BTreeSet::from(["xtask::bin/xtask t".to_string(), "niji-boundary::s18_processes_symbols x".to_string()]);
    for sel in &forward {
        cands.extend(sel.tests.keys().map(|(c, t)| format!("{c}::{t} x")));
        cands.extend(sel.libs.keys().map(|c| format!("{c} x")));
        cands.extend(sel.conf.keys().map(|n| format!("conformance:{n}")));
    }
    let cands: Vec<String> = cands.into_iter().collect();
    let mut seen = (0, 0);
    for (set, sel) in sets.iter().zip(&forward) {
        let (atts, _) = reverse(r, &cands, &branches(&[("b", set)]), Tier::Direct);
        for a in &atts {
            let want = forward_runs(sel, &a.test);
            assert_eq!(!a.hits.is_empty(), want, "{set:?}: {}", a.test);
            if want {
                seen.0 += 1;
                assert!(a.hits[0].reasons.iter().all(|(f, _, _)| set.contains(&f.as_str())), "{set:?}: {a:?}");
            } else {
                seen.1 += 1;
            }
        }
    }
    assert!(seen.0 > 0 && seen.1 > 0, "the sets must both select and leave out tests: {seen:?}");
}

#[test]
fn reverse_arguments_and_failed_ids() {
    // Trace: no spec clause (test-harness tooling; XTASK-AFFECTED-REVERSE).
    let o = opts(&["--reverse", "--failed", "niji::a x", "niji b", "--branch", "one=l1", "--failed", "xtask::bin/xtask y", "--tier", "wide"]).unwrap();
    assert_eq!(o.mode(), Some(Mode::List));
    assert_eq!(o.failed, ["niji::a x", "niji b", "xtask::bin/xtask y"]);
    assert_eq!(o.branches, [("one".to_string(), "l1".to_string())]);
    assert_eq!(o.tier, Tier::Wide);
    assert!(opts(&["--reverse", "--run"]).is_err());
    assert!(opts(&["--reverse", "--files", "a.rs"]).is_err());
    assert!(opts(&["--branch", "a=b"]).is_err(), "--branch needs --reverse");
    assert!(opts(&["--reverse", "--branch", "noeq"]).is_err());
    assert!(opts(&["--reverse", "--branch", "a=x", "--branch", "a=y"]).is_err());
    assert!(opts(&["--help"]).unwrap().help);
    let log = "suites: 3 (2 ok, 1 failed)\nFAILED: niji::a x\nSTEP FAILED: test -p niji\nconformance FAILED: prog: killed by signal 6\nFAILED: niji::a x\n";
    assert_eq!(failed_ids_of(log), ["niji::a x", "conformance:prog"]);
    assert_eq!(FailedId::parse("FAILED: niji::a x"), FailedId::Target("niji".into(), "a".into()));
    assert_eq!(FailedId::parse("niji-mem x"), FailedId::Lib("niji-mem".into()));
    assert_eq!(FailedId::parse("xtask::bin/xtask t"), FailedId::Xtask);
    assert_eq!(FailedId::parse("conformance FAILED: prog: why"), FailedId::Conf("prog".into()));
    assert_eq!(branch_files("# c\n\na/b.rs\n  c.rs \n"), ["a/b.rs", "c.rs"]);
    assert_eq!(json_str("a\"b\\\n\u{1}"), "\"a\\\"b\\\\\\n\\u0001\"");
    assert!(REVERSE_HELP.contains("\"confidence\":\"high|low\"") && USAGE.contains("--reverse"));
}

#[test]
fn the_iconv_names_header_and_the_encoding_reference_map_to_their_tests() {
    // AFFECTED-COVERAGE (#7313): both escalated to FULL before.
    let h = tier(&["csys/util/iconv-names.h"], Tier::Direct);
    assert!(h.no_escalation() && h.train.is_empty(), "{:?} {:?}", h.full, h.train);
    assert!(h.tests.contains_key(&("niji".to_string(), "iconv_cmd_names".to_string())) && h.xtask_cmds.contains("so"));
    let r = tier(&["spec/encoding/reference/BIG5.tsv"], Tier::Direct);
    assert!(r.no_escalation() && r.train.is_empty(), "{:?} {:?}", r.full, r.train);
    assert!(r.gen_prechecks.contains("encodings-gen-check") && r.libs.contains_key("niji"), "{:?}", r.libs);
    assert!(!tier(&["csys/util/iconv-names.h"], Tier::Full).no_escalation(), "--tier full stays FULL");
}

#[test]
fn a_feature_test_set_runs_where_its_files_change() {
    // AFFECTED-COVERAGE: the loader's unit tests (feature `ld`) no ordinary pass builds.
    for (f, set) in [("crates/boundary/src/ld/image.rs", "niji-boundary+ld"), ("crates/boundary/tests/machine_scanners.rs", "niji-boundary+portable-scan"), ("crates/math/src/stats.rs", "niji-math+fastpath-stats"), ("fuzz/src/lib.rs", "niji-fuzz")] {
        assert!(tier(&[f], Tier::Direct).test_sets.contains_key(set), "{f} selects {set}");
    }
    assert!(tier(&["crates/core/src/printf.rs"], Tier::Direct).test_sets.is_empty());
}

#[test]
fn niji_boundary_tests_get_the_second_pass_whatever_selected_them() {
    // AFFECTED-COVERAGE: a niji change selecting boundary targets ran them as host processes only.
    assert!(second_pass(false, "niji-boundary", &["s03_memory_symbols"]) && second_pass(false, "niji-boundary", &[]));
    assert!(!second_pass(false, "niji", &["printf_rules"]) && second_pass(false, "niji", &["s07_stdio_clauses"]));
    assert!(second_pass(true, "niji-math", &[]) && !second_pass(true, "niji-legacy", &[]) && !second_pass(false, "niji-math", &[]));
}

#[test]
fn the_native_pass_runs_only_the_listed_products_targets() {
    // no spec clause: gate tooling (PASS2-PRODUCTS-ONCE, D-X.161), not libc behaviour.
    let ts = ["aio_products", "timers_products", "s03_memory_clauses", "printf_rules"];
    assert_eq!(pass_targets(0, "niji", &ts), ts, "the first pass runs every selected target");
    // A products name outside the area binaries runs in both passes, as the train's native filter leaves it in.
    assert_eq!(pass_targets(1, "niji", &ts), ts, "a products name in niji is not an area module");
    // The area modules of niji-products: the listed ones by module, the rest of their area first pass only.
    let image = ["cold_bss_products", "hot_text_products", "heap_meta_products", "tool_symtab_products"];
    assert_eq!(pass_targets(1, crate::products_area::PACKAGE, &image), ["hot_text_products", "heap_meta_products"]);
    assert_eq!(pass_targets(1, crate::products_area::PACKAGE, &["aio_products", "timers_products", "crt_products"]), ["timers_products"]);
    assert_eq!(pass_targets(1, "niji", &["hot_text_products"]), ["hot_text_products"], "the module name in another crate is not an area module");
    assert_eq!(pass_targets(2, "niji", &ts), ["s03_memory_clauses"], "the interposed pass runs the suite's targets only");
    assert_eq!(pass_targets(1, "niji-math", &["special_cr", "complex_products", "fast64"]), ["complex_products", "fast64"]);
}

#[test]
fn the_native_pass_runs_the_first_shard_only_of_the_listed_kernel_sweeps() {
    // no spec clause: gate tooling (PASS2-KERNEL-SHARD0, D-X.167), not libc behaviour.
    let ts = ["strstr_find", "heap_threads"];
    let native = pass_filter(1, true, "niji-boundary", &ts);
    assert_eq!(native, crate::nextest::pass2_filter("niji-boundary", &ts));
    assert!(native.len() == 2 && native[1].contains("m_16_to_31") && !native[1].contains("small_compare") && native[1].contains("test(/_products_table$/)"), "{native:?}");
    assert!(pass_filter(0, true, "niji-boundary", &ts).is_empty(), "the first pass runs every shard");
    assert!(pass_filter(2, true, "niji-boundary", &ts).is_empty() && pass_filter(1, false, "niji-boundary", &ts).is_empty());
    assert_eq!(pass_filter(1, true, "niji-boundary", &["heap_threads"]), ["-E".to_string(), "not (test(/_products_table$/))".to_string()], "the products-table tests run in the first pass only (D-X.259)");
}

const ENTRY_TEXT: &str = "//! doc\n#![allow(non_camel_case_types)]\n\n#[repr(C, align(4))]\n#[derive(Clone, Copy)]\npub struct div_t {\n    pub quot: i32,\n    pub rem: i32,\n}\n\n#[repr(C)]\n#[derive(Clone, Copy)]\npub struct outer {\n    pub d: [div_t; 2],\n}\n\n#[repr(transparent)]\n#[derive(Clone, Copy)]\npub struct wrap(pub u32);\n";

fn entries(text: &str, hunks: &str) -> Option<Vec<String>> {
    let f = "crates/abi/src/layout.rs";
    entry_change(&diff_of(f, hunks), f, text).map(|s| s.into_iter().collect())
}

#[test]
fn entry_table_diffs_tell_entries_from_code() {
    // no spec clause: AFFECTED-LAYOUT-ROWS. Entries only: the changed entries and the entries containing them.
    let v = |s: &[&str]| Some(s.iter().map(|x| x.to_string()).collect::<Vec<_>>());
    assert_eq!(entries(ENTRY_TEXT, "@@ -8 +8 @@\n-    pub rem: u32,\n+    pub rem: i32,\n"), v(&["div_t", "outer"]), "a member, and the entry holding it");
    assert_eq!(entries(ENTRY_TEXT, "@@ -4 +4 @@\n-#[repr(C, align(8))]\n+#[repr(C, align(4))]\n"), v(&["div_t", "outer"]), "an attribute belongs to the entry after it");
    assert_eq!(entries(ENTRY_TEXT, "@@ -15,0 +16,4 @@\n+\n+#[repr(transparent)]\n+#[derive(Clone, Copy)]\n+pub struct wrap(pub u32);\n"), v(&["wrap"]), "an added entry");
    assert_eq!(entries(ENTRY_TEXT, "@@ -20,6 +19,0 @@\n-\n-#[repr(C)]\n-#[derive(Clone, Copy)]\n-pub union gone {\n-    pub x: [u8; 4],\n-}\n"), v(&["gone"]), "a removed entry (found in the rebuilt base text)");
    assert_eq!(entries(ENTRY_TEXT, "@@ -9,0 +10 @@\n-    pub old: u8,\n"), None, "a `-` line without its `@@` count is not a -U0 hunk of this text");
    assert_eq!(entries(ENTRY_TEXT, "@@ -9 +8,0 @@\n-    pub old: u8,\n"), v(&["div_t", "outer"]), "a removed member");
    assert_eq!(entries(ENTRY_TEXT, "@@ -1 +1 @@\n-//! old\n+//! doc\n"), v(&[]), "a comment changes no entry");
    // Anything else: None (the module's selection, as before).
    assert_eq!(entries(ENTRY_TEXT, "@@ -2 +2 @@\n-#![allow(dead_code)]\n+#![allow(non_camel_case_types)]\n"), None, "an inner attribute");
    let n = ENTRY_TEXT.replace("[div_t; 2]", "[div_t; N]");
    assert_eq!(entries(&n, "@@ -14 +14 @@\n-    pub d: [div_t; 2],\n+    pub d: [div_t; N],\n"), None, "a length that is a constant other code may share");
    let e = ENTRY_TEXT.replace("[div_t; 2]", "[div_t; 1 + 1]");
    assert_eq!(entries(&e, "@@ -14 +14 @@\n-    pub d: [div_t; 2],\n+    pub d: [div_t; 1 + 1],\n"), None, "a const expression in an entry-looking line");
    let m = ENTRY_TEXT.replace("    pub rem: i32,", "    pub rem: pick!(i32),");
    assert_eq!(entries(&m, "@@ -8 +8 @@\n-    pub rem: i32,\n+    pub rem: pick!(i32),\n"), None, "a macro in an entry-looking line");
    let c = format!("{ENTRY_TEXT}pub const LEN: usize = 2;\n");
    assert_eq!(entries(&c, "@@ -19,0 +20 @@\n+pub const LEN: usize = 2;\n"), None, "a constant other code uses");
    let i = ENTRY_TEXT.replace("pub struct wrap(pub u32);\n", "pub struct wrap(pub u32);\nimpl wrap {\n}\n");
    assert_eq!(entries(&i, "@@ -19,0 +20,2 @@\n+impl wrap {\n+}\n"), None, "code (an impl block)");
    assert_eq!(entries(ENTRY_TEXT, "@@ -8 +8 @@\n-    pub rem: u32,\n+    pub rem: i64,\n"), None, "a stale diff (its + line is not the text's)");
    let f = "crates/abi/src/layout.rs";
    assert!(entry_change(&format!("diff --git a/{f} b/{f}\nnew file mode 100644\n--- /dev/null\n+++ b/{f}\n@@ -0,0 +1 @@\n+//! doc\n"), f, ENTRY_TEXT).is_none(), "a new file");
    assert!(entry_change(&diff_of("crates/abi/src/pack.rs", "@@ -1 +1 @@\n-//! x\n+//! doc\n"), f, ENTRY_TEXT).is_none(), "no section for the file");
    assert!(names_word("use x::{div_t, outer};", "div_t") && !names_word("struct_div_t2", "div_t") && !names_word("div_tx", "div_t"));
}

#[test]
fn an_entries_only_layout_change_selects_by_its_entries() {
    // no spec clause: AFFECTED-LAYOUT-ROWS. The real table: `div_t` as if added. Its namers are selected, not the
    // sections of every module naming `layout`; a diff touching code keeps the module's selection.
    let f = "crates/abi/src/layout.rs";
    let module = tier(&[f], Tier::Direct);
    let mut r = Repo { hdr_diff: None, xtask_diff: None, entry_diff: None, ..Repo::load(&root()) };
    let text = r.entry_texts[f].clone();
    let lines: Vec<&str> = text.lines().collect();
    let open = lines.iter().position(|l| *l == "pub struct div_t {").expect("div_t in the table");
    let (first, close) = (open - 2, open + lines[open..].iter().position(|l| *l == "}").expect("its end"));
    let plus: String = lines[first..=close].iter().map(|l| format!("+{l}\n")).collect();
    r.entry_diff = Some(diff_of(f, &format!("@@ -{first},0 +{},{} @@\n{plus}", first + 1, close - first + 1)));
    assert_eq!(r.entry_change(f).map(|s| s.into_iter().collect::<Vec<_>>()), Some(vec!["div_t".to_string()]));
    let s = select_tier(&r, &[f.to_string()], Tier::Direct);
    assert!(s.notes.iter().any(|n| n.contains("entries only")), "{:?}", s.notes);
    assert!(s.tests.keys().all(|k| module.tests.contains_key(k)) && s.conf.keys().all(|k| module.conf.contains_key(k)), "a subset of the module's selection");
    assert!(s.tests.len() < module.tests.len(), "narrower: {} of {}", s.tests.len(), module.tests.len());
    assert!(!s.tests.values().chain(s.conf.values()).any(|w| w.contains("one-hop users")), "no section of the module's users");
    assert!(!s.libs.values().any(|w| w.contains("depends on `niji-abi`")), "no dependents' unit tests by the bounded set");
    for (k, t) in LAYOUT_TESTS {
        assert!(s.tests.contains_key(&(k.to_string(), t.to_string())), "start-up layout test {k}::{t} kept");
    }
    assert!(s.tests.contains_key(&("niji-abi".to_string(), "appendix_c_layouts".to_string())), "the layout test names the entry");
    // Code in the same table: the module's selection, as before.
    let allow = lines.iter().position(|l| l.starts_with("#![allow(")).expect("inner attribute");
    r.entry_diff = Some(diff_of(f, &format!("@@ -{0} +{0} @@\n-#![allow(dead_code)]\n+{1}\n", allow + 1, lines[allow])));
    assert!(r.entry_change(f).is_none());
    let s = select_tier(&r, &[f.to_string()], Tier::Direct);
    assert_eq!(s.tests.keys().collect::<Vec<_>>(), module.tests.keys().collect::<Vec<_>>(), "code: the module's selection");
    // The wide tier is unchanged by the entries.
    r.entry_diff = Some(diff_of(f, &format!("@@ -{first},0 +{},{} @@\n{plus}", first + 1, close - first + 1)));
    assert_eq!(select_tier(&r, &[f.to_string()], Tier::Wide).tests.len(), tier(&[f], Tier::Wide).tests.len());
    // A test file of the crate selects its own target, not the dependents' unit tests.
    let t = tier(&["crates/abi/tests/appendix_c_layouts.rs"], Tier::Direct);
    assert!(t.libs.keys().all(|k| k == "niji-abi"), "{:?}", t.libs);
}

#[test]
fn an_xtask_only_change_builds_the_products_its_tests_run() {
    // no spec clause: AFFECTED-LAYOUT-ROWS (its gate on a role with cleared products: the transcripts ran no
    // program). This module alone selects the xtask tests and nothing that needs products; the transcripts do.
    let (r, s) = sel(&["xtask/src/affected.rs"]);
    assert!(s.xtask_tests && !needs_products(r, &s), "{s:?}");
    assert!(builds_products(&root(), r, &s, false), "the xtask targets that run products get them");
    let (r, none) = sel(&["handoff/AFFECTED-COVERAGE.md"]);
    assert!(!none.xtask_tests && !builds_products(&root(), r, &none, false), "docs: no products");
}

// no spec clause (PLANTS-PRODUCTS-ONCE): whether the unit tests a plant's `cargo test` selects may read the
// products: xtask's by the per-test rule and libtest's filters, another package's by its sources, an unknown or
// unnamed package always
#[test]
fn unit_tests_may_read_products_follows_the_unit_rule() {
    let t = std::env::temp_dir().join(format!("affected-unit-reads.{}", std::process::id()));
    let _ = fs::remove_dir_all(&t);
    for d in ["xtask/src", "crates/pure/src", "crates/reads/src", "crates/empty"] {
        fs::create_dir_all(t.join(d)).unwrap();
    }
    fs::write(t.join("Cargo.toml"), "[workspace]\nmembers = [\"crates/pure\", \"crates/reads\", \"crates/empty\"]\n").unwrap();
    for c in ["pure", "reads", "empty"] {
        fs::write(t.join(format!("crates/{c}/Cargo.toml")), format!("[package]\nname = \"{c}\"\n")).unwrap();
    }
    fs::write(t.join("crates/pure/src/lib.rs"), "pub fn f() {}\n").unwrap();
    fs::write(t.join("crates/reads/src/lib.rs"), "const P: &str = \"libc.a\";\n").unwrap();
    // Built at run time: this file's own text must not name the products (the scan reads it too).
    let reads = format!("mod tests {{\n#[test]\nfn reads_them() {{ let p = root.{}(\"target/{}/lib\"); }}\n#[test]\nfn pure_one() {{}}\n}}\n", "join", "niji");
    fs::write(t.join("xtask/src/a.rs"), reads).unwrap();
    let repo = Repo::load(&t);
    let f = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<String>>();
    let may = |k: Option<&str>, filters: &[String], exact: bool| unit_tests_may_read_products(&t, &repo, k, filters, exact);
    assert!(may(Some("xtask"), &[], false), "all of xtask's unit tests");
    assert!(may(Some("xtask"), &f(&["reads"]), false));
    assert!(may(Some("xtask"), &f(&["pure_one", "reads_them"]), true));
    assert!(!may(Some("xtask"), &f(&["pure"]), false));
    assert!(!may(Some("xtask"), &f(&["reads"]), true), "--exact: a whole name");
    // libtest matches the whole path (`a::tests::reads_them`), modules included.
    for sel in ["a::", "a::tests::reads", "a::tests", "::tests::", "ts::rea", "a:", "tests", "a::tests::reads_them"] {
        assert!(may(Some("xtask"), &f(&[sel]), false), "{sel}");
    }
    assert!(may(Some("xtask"), &f(&["a::tests::reads_them"]), true));
    // main.rs declares every module inside `modules` (xtask/build.rs): the whole path starts with it.
    assert!(may(Some("xtask"), &f(&["modules::a::tests::reads_them"]), true), "--exact: the path under `modules`");
    for sel in ["b::", "a::other::reads", "a::tests::pure", "tests::x"] {
        assert!(!may(Some("xtask"), &f(&[sel]), false), "{sel}");
    }
    assert!(!may(Some("xtask"), &f(&["b::tests::reads_them"]), true));
    assert!(!may(Some("pure"), &[], false));
    assert!(may(Some("reads"), &f(&["anything"]), false));
    assert!(may(Some("empty"), &[], false), "no sources: unsure");
    assert!(may(Some("unknown"), &[], false) && may(None, &[], false));
    let _ = fs::remove_dir_all(&t);
}

// XTASK-GATE-HONEST item 1: a target that reaches a product-needing file only through `#[path]` (niji-products' corpus
// modules include core's `support/corpus.rs`, which links `target/niji/libc.a`) needs the products.
#[test]
fn a_target_reaching_products_through_a_path_attribute_needs_them() {
    // no spec clause: test tooling (XTASK-GATE-HONEST), not libc behaviour.
    let d = std::env::temp_dir().join(format!("xtask-path-products-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("a/tests/text")).unwrap();
    std::fs::create_dir_all(d.join("b/tests/support")).unwrap();
    std::fs::write(d.join("a/tests/text/x_products.rs"), "#[path = \"../../../b/tests/support/corpus.rs\"]\nmod corpus;\n").unwrap();
    std::fs::write(d.join("b/tests/support/corpus.rs"), "#[path = \"inner.rs\"]\nmod inner;\nfn f() {}\n").unwrap();
    std::fs::write(d.join("b/tests/support/inner.rs"), "const L: &str = \"target/niji/libc.a\";\n").unwrap();
    let own = d.join("a/tests/text/x_products.rs");
    assert!(!names_products(&std::fs::read_to_string(&own).unwrap()), "its own text names no product");
    let got = super::repo::path_included_text(std::slice::from_ref(&own));
    assert!(names_products(&got), "followed transitively through two #[path] files: {got:?}");
    let _ = std::fs::remove_dir_all(&d);
    // In the tree: the corpus modules are classified as products tests (the gate's products step builds before them).
    for t in ["regex_corpus_products", "printf_corpus_products"] {
        assert_eq!(repo().test_uses_products(Some(crate::products_area::PACKAGE), t), Some(true), "{t} reaches corpus.rs by #[path]");
    }
}

// XTASK-GATE-HONEST item 2: a run's steps are planned at their measured peaks; steps whose peaks together exceed the
// cap never run side by side, an unmeasured step is planned at the conservative fallback.
#[test]
fn a_plan_whose_peaks_exceed_the_cap_is_split() {
    // no spec clause: test tooling (XTASK-GATE-HONEST), not libc behaviour.
    use super::memory::{admits, parse_peaks, step_estimate, UNMEASURED_BYTES};
    const G: u64 = 1 << 30;
    let peaks = parse_peaks("8589934592\tniji-kernel tests\n7516192768\tniji-boundary tests\nnot a line\n-1\tbad\n1073741824\tniji tests\n");
    assert_eq!(peaks.len(), 3, "the malformed lines are left out: {peaks:?}");
    let keys = ["niji-kernel tests", "niji-boundary tests", "niji tests", "never measured"];
    let est: Vec<u64> = keys.iter().map(|k| step_estimate(&peaks, k)).collect();
    assert_eq!(est, [10 * G, 35 * G / 4, 5 * G / 4, UNMEASURED_BYTES]);
    // Greedy admission as `run_steps` does it, four slots, a 16 GiB room: which steps ever run together.
    let room = Some(16 * G);
    let (mut running, mut reserved, mut together) = (Vec::new(), 0u64, Vec::new());
    for (i, e) in est.iter().enumerate() {
        if admits(reserved, *e, room, running.len()) {
            running.push(i);
            reserved += e;
        }
        together.push(running.clone());
    }
    assert_eq!(running, [0, 2, 3], "kernel (10 GiB) and boundary (8.75 GiB) exceed 16 GiB together: split");
    assert!(reserved <= 16 * G);
    // Alone, a step larger than the room still runs (it cannot be split further); unknown room: the slots decide.
    assert!(admits(0, 20 * G, room, 0) && !admits(G, 20 * G, room, 1) && admits(40 * G, 20 * G, None, 3));
}

// XTASK-GATE-HONEST item 2: a step stopped by the memory cap or a signal is a tooling red naming the cap and the peak.
#[test]
fn a_cap_stop_is_reported_as_tooling() {
    // no spec clause: test tooling (XTASK-GATE-HONEST).
    use super::memory::cap_stop;
    const G: u64 = 1 << 30;
    let why = cap_stop(false, None, 1, Some(16 * G), 17 * G + G / 5).expect("an OOM kill during the step is a cap stop");
    assert!(why.starts_with("TOOLING, not the change") && why.contains("16.00 GiB memory cap") && why.contains("17.20 GiB"), "{why}");
    let why = cap_stop(false, Some(15), 0, Some(16 * G), G).expect("a signal ending the step is a stop");
    assert!(why.contains("signal 15") && why.contains("1.00 GiB"), "{why}");
    assert_eq!(cap_stop(false, None, 0, Some(16 * G), G), None, "an ordinary failure stays the change's");
    assert_eq!(cap_stop(true, None, 3, Some(16 * G), G), None, "a step that passed is not stopped");
    // cgroup v2 counts are hierarchical: a kill in /a/b raises /a/b and /a; a sibling's (/a/c) raises /a only. Only
    // this process's own cgroup (/a/b) is read. A sibling's OOM kill while a step fails (another gate under the same
    // slice) leaves the failure the change's; a kill of the step's own process counts once.
    let (own, parent) = (std::cell::Cell::new(2u64), std::cell::Cell::new(5u64));
    let events = |p: &str| match p {
        "/sys/fs/cgroup/a/b/memory.events" => Some(format!("low 0\noom 2\noom_kill {}\n", own.get())),
        "/sys/fs/cgroup/a/memory.events" => Some(format!("oom_kill {}\n", parent.get())),
        _ => None,
    };
    assert_eq!(super::memory::oom_kills("0::/a/b\n", &events), 2);
    for (ours, want) in [(false, None), (true, Some(1))] {
        // Each count read is followed by a kill (one lands while the step runs): the sibling's, or ours.
        let kills = || {
            let k = super::memory::oom_kills("0::/a/b\n", &events);
            parent.set(parent.get() + 1);
            own.set(own.get() + u64::from(ours));
            k
        };
        let (status, peak, killed) = super::memory::run_watched_with("xtask-gate-honest kills", Command::new("false").arg("x"), &kills).unwrap();
        assert_eq!(cap_stop(status.success(), None, killed, Some(16 * G), peak).map(|_| killed), want, "our kill: {ours}");
    }
    // A step whose own process a signal ends: run through the watcher, the status carries the signal.
    let mut cmd = Command::new("sh");
    cmd.args(["-c", "kill -TERM $$"]);
    let (status, _, killed) = super::memory::run_watched("xtask-gate-honest self-test", &mut cmd).unwrap();
    use std::os::unix::process::ExitStatusExt;
    assert_eq!((status.signal(), killed), (Some(15), 0));
    assert!(super::memory::measured("xtask-gate-honest self-test").is_some(), "its peak is kept for the record");
}

// XTASK-GATE-HONEST item 3: a run stopped mid-build leaves its marker; the next run cleans each workspace crate whose
// rlib was written since, and only those, before it builds.
#[test]
fn a_stopped_build_is_cleaned_before_the_next_run_builds() {
    // no spec clause: test tooling (XTASK-GATE-HONEST).
    use super::memory::{distrust_stopped_build, marker_read, written_since, BUILD_MARKER};
    use std::time::{Duration, SystemTime};
    let d = std::env::temp_dir().join(format!("xtask-stopped-build-{}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    let deps = d.join("target/debug/deps");
    fs::create_dir_all(&deps).unwrap();
    let start = SystemTime::now() - Duration::from_secs(600);
    let stamp = |f: &str, t: SystemTime| {
        let file = fs::File::create(deps.join(f)).unwrap();
        file.set_modified(t).unwrap();
    };
    stamp("libniji_boundary-0123abcd.rlib", start + Duration::from_secs(60));
    stamp("libniji_kernel-4567ef01.rlib", start - Duration::from_secs(60));
    stamp("libserde-89ab.rlib", start + Duration::from_secs(60));
    let names = vec!["niji-boundary".to_string(), "niji-kernel".to_string()];
    assert_eq!(written_since(&d.join("target"), &names, start), ["niji-boundary"]);
    // The killed run's marker, then a rerun with a cargo that records what it is asked.
    let secs = start.duration_since(SystemTime::UNIX_EPOCH).unwrap().as_secs();
    fs::write(d.join("target").join(BUILD_MARKER), format!("{secs}\trun 1 did not end")).unwrap();
    assert_eq!(marker_read(&format!("{secs}\tx")).0, SystemTime::UNIX_EPOCH + Duration::from_secs(secs));
    let cargo = d.join("cargo");
    fs::write(&cargo, format!("#!/bin/sh\necho \"$@\" >> {}\n", d.join("asked").display())).unwrap();
    fs::set_permissions(&cargo, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    distrust_stopped_build(&d, cargo.to_str().unwrap(), &names).unwrap();
    assert_eq!(fs::read_to_string(d.join("asked")).unwrap(), "clean -p niji-boundary\n");
    // A fresh marker for this run; a run that ends with nothing stopped removes it, and the next run cleans nothing.
    assert!(fs::read_to_string(d.join("target").join(BUILD_MARKER)).unwrap().contains("did not end"));
    super::memory::end_build(&d);
    assert!(!d.join("target").join(BUILD_MARKER).exists());
    distrust_stopped_build(&d, cargo.to_str().unwrap(), &names).unwrap();
    assert_eq!(fs::read_to_string(d.join("asked")).unwrap(), "clean -p niji-boundary\n", "no second clean");
    // The real writers in a run's order: its marker, then one stopped step, then a second: end_build sees every stop
    // and keeps the marker, and the next run cleans what this run built.
    let marker = d.join("target").join(BUILD_MARKER);
    super::memory::mark_stopped(&d, "test -p niji-a");
    super::memory::end_build(&d);
    assert_eq!(marker_read(&fs::read_to_string(&marker).expect("one stop keeps the marker")).1, "stopped steps: test -p niji-a");
    super::memory::mark_stopped(&d, "test -p niji-b");
    super::memory::end_build(&d);
    assert_eq!(marker_read(&fs::read_to_string(&marker).expect("two stops keep the marker")).1, "stopped steps: test -p niji-a, test -p niji-b");
    stamp("libniji_kernel-4567ef01.rlib", SystemTime::now());
    distrust_stopped_build(&d, cargo.to_str().unwrap(), &names).unwrap();
    assert_eq!(fs::read_to_string(d.join("asked")).unwrap(), "clean -p niji-boundary\nclean -p niji-kernel\n", "the next run cleans the stopped run's build");
    let _ = fs::remove_dir_all(&d);
}

// XTASK-GATE-HONEST item 6: a change to a workspace manifest (the crate graph's edges, the hot crates' profiles)
// selects the Rust dylib build and the start-up layout gate in the per-fix tiers; another file does not.
#[test]
fn a_manifest_change_selects_the_rust_dylib_and_the_layout_gate() {
    // no spec clause: test tooling (XTASK-GATE-HONEST).
    // An ld.so-only crate's manifest: the dylib build, no layout step (`image_changes_select_the_start_up_layout_tests`).
    let s = tier(&["crates/ld-so/Cargo.toml"], Tier::Direct);
    assert!(s.xtask_cmds.contains("rust-dylib") && !s.xtask_cmds.contains("layout-check"), "{:?}", s.xtask_cmds);
    // crates/Cargo.toml is the product workspace root: its profiles build libc.a.
    for f in ["Cargo.toml", "crates/Cargo.toml", "crates/kernel/Cargo.toml"] {
        for t in [Tier::Direct, Tier::Wide] {
            let s = tier(&[f], t);
            assert!(s.xtask_cmds.contains("rust-dylib") && s.xtask_cmds.contains("layout-check") && s.example_steps, "{f} ({t:?}): {:?}", s.xtask_cmds);
            for (k, n) in LAYOUT_TESTS {
                assert!(s.tests.contains_key(&(k.to_string(), n.to_string())), "{f} ({t:?}): {k}::{n} not selected");
            }
        }
    }
    for f in ["fuzz/Cargo.toml", "crates/kernel/src/lib.rs", "Cargo.lock"] {
        assert!(!tier(&[f], Tier::Direct).xtask_cmds.contains("rust-dylib"), "{f} selects no dylib build");
    }
}

// Trace: no spec clause (gate tooling). Edits to `headers/*.h.in` or `libc-include/*.h` must run C/C++ header
// compilation (`header_check.py`) in the direct and wide tiers, not only string-comparison generator checks.
#[test]
fn header_edits_select_header_check_in_direct_tier() {
    for f in ["headers/stdio.h.in", "libc-include/stdio.h", "headers/sys/socket.h.in", "libc-include/sys/socket.h"] {
        for t in [Tier::Direct, Tier::Wide] {
            let s = tier(&[f], t);
            assert!(s.header_check, "{f} ({t:?}) must select header_check");
            assert!(s.gen_prechecks.contains("headers-gen-check"), "{f} ({t:?}): {:?}", s.gen_prechecks);
        }
    }
    for f in ["spec/clauses.tsv", "include/niji/native.h", "docs/plants.md"] {
        assert!(!tier(&[f], Tier::Direct).header_check, "{f} should not select header_check");
    }
    let step = header_check_step(&root());
    assert_eq!(step.products, ProductsUse::None);
    assert_eq!(step.cmd.get_program(), "python3");
    let args: Vec<String> = step.cmd.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
    let expected = root().join("spec").join("tools").join("header_check.py").to_string_lossy().into_owned();
    assert_eq!(args, vec!["-I".to_string(), expected]);
}

// Trace: no spec clause (gate tooling). Edits to `XTASK_AUDITS` modules that register checks in `STATIC_CHECKS` (or
// helper modules they call) must select `cargo xtask static` so their own static checks execute.
#[test]
fn xtask_audit_edits_select_static_checks() {
    for f in [
        "xtask/src/policy.rs",
        "xtask/src/engine_lint.rs",
        "xtask/src/forkalloc.rs",
        "xtask/src/mode_reads.rs",
        "xtask/src/fs_order.rs",
        "xtask/src/trust_open.rs",
    ] {
        let (_, s) = sel(&[f]);
        assert!(s.no_escalation(), "{f} must not escalate to FULL: {s:?}");
        assert!(s.xtask_cmds.contains("static"), "{f} must select `static`: {:?}", s.xtask_cmds);
    }
    // Every `XTASK_AUDITS` file that declares `STATIC_CHECKS` must include `"static"` in its commands.
    let decl = ["pub(crate) const ", "STATIC_CHECKS: &[(&str, crate::StaticCheck)] = &["].concat();
    for (path, cmds) in XTASK_AUDITS {
        let text = read(&root().join(path));
        if text.contains(&decl) {
            assert!(cmds.contains(&"static"), "{path} declares STATIC_CHECKS but XTASK_AUDITS omits \"static\"");
        }
    }
}

// Trace: no spec clause (gate tooling). `header_symbols` strips trailing and inline `/* ... */` and `// ...` comments
// instead of dropping lines ending in `*/`, while still escalating structural lines or partial multi-line comments.
#[test]
fn header_symbols_strips_trailing_and_inline_comments() {
    let head = "diff --git a/csys/include/h.h b/csys/include/h.h\n--- a/csys/include/h.h\n+++ a/csys/include/h.h\n@@ -1,0 +2,4 @@\n";
    let d = |body: &str| format!("{head}{body}");
    assert_eq!(
        header_symbols(
            &d(
                "+int niji_foo(int x); /* trailing block comment */\n\
                 -long niji_bar(void); // trailing line comment\n\
                 +void * /* ret */ niji_baz(void *p) /* attr */; /* c1 */ /* c2 */\n\
                 +/* leading */ int niji_qux(int a); // /* ok */\n\
                 +/* opening multi-line comment\n\
                 + * middle line\n\
                 + * closing line */\n\
                 +*/\n"
            ),
            "csys/include/h.h",
        ),
        Some(vec!["niji_bar".to_string(), "niji_baz".to_string(), "niji_foo".to_string(), "niji_qux".to_string()])
    );
    for bad in [
        "+struct niji_s { int x; }; /* comment */\n",
        "+#define NIJI_X 1 /* comment */\n",
        "+int niji_foo(int x); /* unclosed comment\n",
        "+*/ struct niji_s { int x; };\n",
        "+ * end */ int niji_foo(int x);\n",
        "+prose */ int niji_foo(int x);\n",
    ] {
        assert_eq!(header_symbols(&d(bad), "csys/include/h.h"), None, "{bad:?}");
    }
}
