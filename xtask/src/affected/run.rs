//! Running a selection: the step list, its memory and CPU slots, and the passes over the test targets.

use super::*;

pub(super) fn run_selection(root: &Path, repo: &Repo, sel: &Selection, with_exports: bool, run: usize) -> Result<(), String> {
    let started = Instant::now();
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let log = root.join("target").join(run_log_name(run));
    let _ = fs::create_dir_all(root.join("target"));
    let _ = fs::remove_file(&log);
    let mut ok = true;
    let mut skipped: Vec<String> = Vec::new();
    // REPEAT-BUILD-ONCE: a later run of `--repeat` reruns the tests only; run 1 ran the checks and built the products.
    let rerun = !checks_in_run(run);
    if !rerun {
        run_prechecks_or_stop(root, &log, sel)?;
    }
    if !sel.full.is_empty() {
        println!("escalated to FULL: running the workspace clippy and `cargo xtask test`, each step as soon as what it needs has ended");
        // Step times (XTASK-TEST-STEP-TIMES): a `step:` line per step on the console, those the steps wrote to the log
        // among them, and the summary of all of them, slowest first.
        let mut times = crate::steptime::Steps::default();
        let (stubs_again, test_args) = full_steps(sel);
        if stubs_again {
            ok &= times.time("stubs", || step(root, &log, "stubs", Command::new(&cargo).args(["xtask", "stubs"])));
        }
        let cpus = std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get);
        let host = host_free_cpus(&read(Path::new("/proc/stat")), &read(Path::new("/proc/loadavg")));
        let (slots, why) = step_slots(memory_room(), cpus, host);
        println!("note: {why}");
        let from = fs::metadata(&log).map_or(0, |m| m.len());
        let cheap = !test_args.contains(&crate::precheck::CHEAP_DONE);
        let long = std::env::var("NIJI_NO_VERDICT_CACHE").as_deref() == Ok("1");
        let plan = full_plan(&own_image(), cheap, long, slots > 1);
        for (label, o, _) in run_steps(root, &log, plan, slots, cpus) {
            ok &= o == Outcome::Ok;
            if label == CLIPPY_LABEL {
                // TOOLS-7 (1): the clippy step's whole output in one file, so a red shows every error with its context.
                let dest = root.join("target").join("clippy.log");
                let _ = fs::write(&dest, log_section(&read(&log), CLIPPY_LABEL));
                if o != Outcome::Ok {
                    println!("        full output of the failed step: {}", dest.display());
                }
            }
        }
        let bytes = fs::read(&log).unwrap_or_default();
        for (name, secs) in String::from_utf8_lossy(&bytes[(from as usize).min(bytes.len())..]).lines().filter_map(crate::steptime::parse) {
            if name == "clippy-workspace" || VALIDATION_SELF_TESTS.contains(&name) {
                times.add(name, Duration::from_secs_f64(secs));
            } else if name.contains('/') {
                // The remez binary's per-fit lines are parts of the `remez-check` step: shown, not summed again.
                println!("{}", crate::steptime::line(name, Duration::from_secs_f64(secs)));
            } else {
                times.add(&format!("test/{name}"), Duration::from_secs_f64(secs));
            }
        }
        times.print_summary();
    } else {
        if sel.only {
            println!("ONLY mode: the named binaries, no stubs, policy checks or clippy. NOT A GATE.");
        } else if rerun {
            println!("repeat run {run}: the selected tests only (run 1 ran the stubs, policy checks and clippy)");
        } else {
            ok &= check_logged(&log, "stubs", crate::spec::stubs(root, false)).is_ok();
            // Each check on its own, so the log names every one that failed (TOOLS-9: a summary said "static checks
            // ok" while K5 had failed; the failing names were only in the console output).
            ok &= check_logged(&log, "purity", crate::policy::purity(root)).is_ok();
            ok &= check_logged(&log, "unsafe-audit", crate::policy::unsafe_audit(root)).is_ok();
            ok &= check_logged(&log, "csys-audit", crate::policy::csys_audit(root)).is_ok();
            if sel.k5 {
                ok &= check_logged(&log, "K5 (ffi.rs and niji_csys.h agree)", crate::csys::machine_decls_match(root)).is_ok();
            }
        }
        if !rerun && !sel.clippy.is_empty() {
            // The workspace, as the gate runs it: per-package feature unification differs and
            // would report (or hide) lints the gate does not. Incremental, so cheap.
            let mut cmd = Command::new(&cargo);
            cmd.args(["clippy", "--workspace", "--all-targets", "--all-features", "--", "-D", "warnings"]);
            ok &= step_saving(root, &log, &format!("clippy --workspace (changed: {})", sel.clippy.keys().cloned().collect::<Vec<_>>().join(", ")), &mut cmd, "clippy.log");
        }
        // Per crate: its unit tests and its selected targets, then (as the gate does, for the crates
        // that can link the boundary) again as libniji processes (PASS2-NATIVE-RUNNER) and, for the
        // targets of the interposed suite among them (`nextest::interposed`, ruling #6820), with
        // the exports interposed.
        let mut per: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for (c, t) in sel.tests.keys() {
            per.entry(c).or_default().push(t);
        }
        for c in sel.libs.keys() {
            per.entry(c).or_default();
        }
        let interpose = with_exports || (!sel.only && sel.clippy.keys().any(|c| matches!(c.as_str(), "niji-mem" | "niji-rt" | "niji-kernel" | "niji-abi" | "niji-boundary")));
        if !interpose {
            println!("note: the second pass (native and exports-interposed) runs for niji-boundary's selected tests and niji's clause tests only (no change in mem, rt, kernel, abi or boundary); --with-exports runs it for all");
        }
        // `niji`'s clause tests take caller-owned blocks (`getifaddrs`, `strdup`, ...) from the C
        // family, which is a poisoning libniji heap only in the second pass (the products' heap
        // natively, `pass2::products_perturb`; the test heap with the exports interposed): there its
        // poisoned frees catch a read after `free` (FREE-POISON-TESTS-2), so they always get the
        // second pass.
        // niji-boundary's selected targets and unit tests always get it (AFFECTED-COVERAGE): their code is the
        // products' code, so a change elsewhere that selects them (a niji module they call) reaches the products too,
        // and before this a test bug that shows only in a libniji process sat on next unseen by the direct tier.
        let second = |c: &str, ts: &[&str]| second_pass(interpose, c, ts);
        // The native pass runs on the products.
        let products = builds_products(root, repo, sel, per.iter().any(|(c, ts)| second(c, ts)));
        if products && rerun {
            println!("products: reusing the build of run 1 (repeat run {run} builds nothing)");
        }
        let products = builds_in_run(run, products);
        // AFFECTED-LAYOUT-ROWS-2: the products build, the xtask tests and the crates' test passes are the steps of one
        // bounded run (`run_steps`): a step starts when the steps it needs have ended, up to `step_slots` at a time
        // (memory and free CPUs); each step's output is printed and logged in one piece, in this order.
        let cpus = std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get);
        let host = host_free_cpus(&read(Path::new("/proc/stat")), &read(Path::new("/proc/loadavg")));
        let (slots, why) = step_slots(memory_room(), cpus, host);
        let overlap = slots > 1;
        println!("note: {why}");
        // The native pass's runner, made once by the first native step (`pass2::prepare`); `Err` once it failed. The
        // native pass's lock of this tree (`pass2::lock`), taken with the runner and held to the end of the run.
        let runner: Runner = std::sync::Mutex::new(None);
        let native_lock = std::sync::Mutex::new(None);
        let mut steps: Vec<RunStep<'_>> = Vec::new();
        // Every step declares what it does with the products (`ProductsUse`); `wire_products` adds the waits.
        let built = products.then(|| {
            steps.push(products_step(root, &cargo, overlap));
            steps.len() - 1
        });
        if sel.xtask_tests {
            let mut xtask = |label: &str, args: &[String], reads: bool| {
                steps.push(xtask_test_step(&cargo, label, args, reads));
            };
            if built.is_some() {
                // GATE-BOUNDED-PARALLEL (D-X.142, records/decisions/D-X/D-X.142.toml): the xtask tests that run no
                // products go beside the products build; the targets that run products go after it.
                // AFFECTED-LAYOUT-ROWS-2: so do the unit tests that read products.
                let (beside, after, units) = xtask_test_split(root);
                xtask(XTASK_BESIDE_LABEL, &beside, false);
                if !after.is_empty() {
                    xtask("xtask tests on the fresh products", &after, true);
                }
                if !units.is_empty() {
                    xtask("xtask unit tests on the fresh products", &units, true);
                }
            } else {
                xtask("xtask unit tests", &["test", "-p", "xtask"].map(String::from), false);
            }
        } else if sel.xtask_narrowed() {
            // XTASK-RECORD-READERS: the record readers only; a part that may read products runs after their build.
            let (units_need, itests_need) = narrowed_products(root, sel);
            let r = &sel.xtask_readers;
            if !r.units.is_empty() {
                let mut args: Vec<String> = ["test", "-p", "xtask", "--bins", "--"].map(String::from).to_vec();
                args.extend(r.units.keys().cloned());
                steps.push(xtask_test_step(&cargo, XTASK_READERS_LABEL, &args, built.is_some() && units_need));
            }
            if !r.itests.is_empty() {
                let mut args: Vec<String> = ["test", "-p", "xtask"].map(String::from).to_vec();
                args.extend(r.itests.keys().flat_map(|t| ["--test".to_string(), t.clone()]));
                let label = "xtask integration tests that read the changed files";
                steps.push(xtask_test_step(&cargo, label, &args, built.is_some() && itests_need));
            }
        }
        let nextest = crate::nextest::available(&cargo);
        let grouped = test_group_binaries(&read(&root.join(".config/nextest.toml")));
        let mut native_setup: Option<usize> = None;
        for (c, ts) in &per {
            // One crate's steps run one after the other, in today's order: the same tests in two passes at once could
            // meet in the files they write. Different crates' steps may run side by side.
            let mut prev: Option<usize> = None;
            for pass in 0..3 {
                if pass > 0 && !second(c, ts) {
                    continue;
                }
                // A pass left with no target and no unit tests is not run (no `--test` would run all).
                let ts = pass_targets(pass, c, ts);
                let lib = sel.libs.contains_key(*c) && (pass < 2 || crate::nextest::interposed(c, ""));
                if pass > 0 && ts.is_empty() && !lib {
                    continue;
                }
                // The first pass: what runs no products (`first_pass_split`) goes beside the products build, the
                // products targets after it, as a step of their own. Without the overlap, one step as before.
                let mut parts = vec![(ts.clone(), lib, built.is_some() && pass > 0, "")];
                if pass == 0 && built.is_some() {
                    let (early, early_lib, late, late_lib) = first_pass_split(repo, root, c, &ts, lib);
                    let late_runs = !late.is_empty() || late_lib;
                    parts = if !overlap || (late_runs && early.is_empty() && !early_lib) {
                        vec![(ts.clone(), lib, late_runs, "")]
                    } else if !late_runs {
                        vec![(early, early_lib, false, "")]
                    } else {
                        vec![(early, early_lib, false, ""), (late, late_lib, true, " (products targets)")]
                    };
                }
                for (ts, lib, needs_products, part) in parts {
                    let mut selection = vec!["-p".to_string(), c.to_string()];
                    if lib {
                        selection.push(unit_tests_flag(repo, c).to_string());
                    }
                    // PRODUCTS-AREA-BINARIES: a module of an area binary is built as its area, once, and kept by name.
                    let (bins, keep) = crate::products_area::cargo_selection(c, &ts);
                    selection.extend(bins);
                    // Through nextest when the gate's `xtask test` uses it (`nextest.rs`): the same
                    // runner and serial groups, and the summary lines of a `cargo test` log.
                    let mut cmd = Command::new(&cargo);
                    crate::nextest::poison(&mut cmd);
                    if nextest {
                        cmd.args(["xtask", "nextest"]);
                    } else {
                        cmd.arg("test");
                    }
                    cmd.args(&selection);
                    if pass == 2 {
                        cmd.args(["--features", crate::nextest::INTERPOSED_FEATURES]);
                    }
                    cmd.args(with_modules(pass_filter(pass, nextest, c, &ts), nextest, keep.as_deref()));
                    let label = format!("test -p {c}{}{part}", match pass {
                        0 => "",
                        1 => " (native)",
                        _ => " (exports interposed)",
                    });
                    let mut s = RunStep::new(&label, cmd, Some(c), true);
                    s.tests = true;
                    s.group = in_test_group(grouped.as_ref(), c, lib, &ts);
                    s.after.extend(prev);
                    if needs_products {
                        s.products = ProductsUse::Reads;
                    }
                    if pass == 1 {
                        // The set-up needs the products only: a step of its own that starts when they are built,
                        // not in the first native step's turn after its crate's first pass (D-X.257).
                        let setup = *native_setup.get_or_insert_with(|| {
                            steps.push(native_setup_step(root, &runner, &native_lock));
                            steps.len() - 1
                        });
                        s.after.push(setup);
                        let (runner, native_lock, cargo, c) = (&runner, &native_lock, &cargo, c.to_string());
                        s.prep = Some(Box::new(move |log: &Path, cmd: &mut Command, out: &mut dyn std::io::Write| {
                            let Ok(r) = native_runner(root, runner, native_lock, log, out) else { return false };
                            if check_into(log, &format!("native copies of -p {c}"), crate::pass2::patch_listed(cargo, root, &selection).map(|_| ()), out).is_err() {
                                return false;
                            }
                            cmd.env(if nextest { crate::pass2::RUNNER_VIA } else { crate::pass2::RUNNER_VAR }, r).env(crate::pass2::PASS_VAR.0, crate::pass2::PASS_VAR.1);
                            true
                        }));
                    }
                    steps.push(s);
                    prev = Some(steps.len() - 1);
                }
            }
        }
        // Conformance and the xtask commands that need no products, or only built ones, are steps too, not a serial
        // tail after every step (D-X.257; `command_steps`). Beside other steps an xtask command runs this fresh
        // binary, as the products build does.
        let conf: Vec<&str> = sel.conf.keys().map(String::as_str).collect();
        let conf_step = (!conf.is_empty()).then(|| {
            steps.push(conformance_step(&conf));
            steps.len() - 1
        });
        let (cmd_steps, tail_cmds) = command_steps(&sel.xtask_cmds, &cargo, overlap);
        steps.extend(cmd_steps);
        if sel.header_check && !sel.xtask_tests {
            steps.push(header_check_step(root));
        }
        wire_products(&mut steps);
        let conf_at = conf_step.map(|i| steps[i].label.clone());
        for (label, outcome, skip_ok) in run_steps(root, &log, steps, slots, cpus) {
            if conf_at.as_ref() == Some(&label) && outcome != Outcome::Ok {
                // D-X.27: the failed programs' report, on the console (where `cargo xtask plants` matches a message).
                print!("{}", conformance_report(root, &read(&log), &label));
            }
            match outcome {
                Outcome::Ok => {}
                Outcome::Skipped if skip_ok => skipped.push(label),
                _ => ok = false,
            }
        }
        for id in sel.test_sets.keys() {
            let Some(r) = crate::coverage::by_id(id) else { continue };
            let label = format!("test set {id}");
            match r.command(root, &cargo) {
                Err(e) => {
                    log_step_failed(&log, &label, &e);
                    ok = false;
                }
                Ok(mut cmd) => match step_out(root, &log, &label, &mut cmd, Some(r.krate), &mut std::io::stdout()) {
                    Outcome::Ok => {}
                    Outcome::Skipped => skipped.push(label),
                    Outcome::Failed => ok = false,
                },
            }
        }
        for c in tail_cmds {
            // A command may carry its flags (`math-gen --check`).
            ok &= step(root, &log, &format!("cargo xtask {c}"), Command::new(&cargo).arg("xtask").args(c.split_whitespace()));
        }
        for s in sel.scripts.keys() {
            ok &= step(root, &log, &format!("validation self-test {s}"), Command::new("bash").arg(s));
        }
    }
    println!("--- summary ({}), log {}", format_args!("{:.0}s", started.elapsed().as_secs_f64()), log.display());
    let text = read(&log);
    print!("{}", summary(&text));
    println!("SKIPPED lines: {} (tests that skipped part of their checks because a tool or capability was absent; they tested less)", count_skips(&text));
    print!("{}", near_edge_report(&text));
    if !skipped.is_empty() {
        println!("skipped (no test matched the selection; counted apart, not a failure): {} - {}", skipped.len(), skipped.join("; "));
    }
    println!("affected: {}{}", if ok { "ok" } else { "FAILED" }, if sel.only { " (ONLY mode: named binaries, NOT A GATE)" } else { "" });
    if !ok {
        // D-X.23: test builds carry no DWARF; panics still name file:line (core::panic::Location).
        println!("hint: for a debugger or source-level backtrace, rerun the red test with debuginfo: CARGO_PROFILE_DEV_DEBUG=full cargo xtask affected --only <target> --run");
    }
    let _ = repo;
    if ok { Ok(()) } else { Err("a selected test or check failed".into()) }
}

/// C/C++ header compilation check step (`header_check.py`) for changes to `headers/` or `libc-include/`.
/// Compiles against `libc-include/` with `-nostdinc` and needs no built products.
pub(super) fn header_check_step<'a>(root: &Path) -> RunStep<'a> {
    let mut cmd = Command::new("python3");
    let script = root.join("spec").join("tools").join("header_check.py");
    cmd.arg("-I").arg(script);
    RunStep::new("header compilation check (header_check.py)", cmd, None, false)
}

/// The products step's command. Alone it is `cargo xtask so`. Beside other steps it runs in its own view of the tree
/// (`tools/so_view.py`, D-X.191), so its read watcher sees the build's opens and not the tests', and runs this
/// process's image directly (`cargo run` would wait for the `target/debug` build lock a `cargo test` holds):
/// `/proc/<pid>/exe`, this image even while cargo replaces `target/debug/xtask`, which so_view.py opens before it
/// makes the view (inside the view's user namespace that link is refused).
fn products_command(root: &Path, cargo: &str, overlap: bool) -> Command {
    if !overlap {
        let mut cmd = Command::new(cargo);
        cmd.args(["xtask", "so"]);
        return cmd;
    }
    let mut cmd = Command::new("python3");
    cmd.arg("-I").arg(root.join(crate::so_cache::VIEW_SCRIPT)).arg(root).arg("--");
    cmd.arg(format!("/proc/{}/exe", std::process::id())).arg("so");
    // A change that makes the build read a tree file outside the cache key fails its own gate here.
    cmd.env(crate::so_cache::READS_ENV, crate::so_cache::READS_KEY);
    cmd
}

/// the label of the native pass set-up step.
pub(super) const NATIVE_SETUP_LABEL: &str = "native pass set-up (prefixed loader, lib/, runner)";

/// The native pass's runner of a run ([`native_runner`]) and the native-pass lock it holds.
pub(super) type Runner = std::sync::Mutex<Option<Result<String, ()>>>;
pub(super) type NativeLock = std::sync::Mutex<Option<crate::so::FileLock>>;

/// The native pass set-up, a step of its own that reads the products and makes the runner ([`native_runner`]).
pub(super) fn native_setup_step<'a>(root: &'a Path, runner: &'a Runner, native_lock: &'a NativeLock) -> RunStep<'a> {
    let mut st = RunStep::new(NATIVE_SETUP_LABEL, Command::new("true"), None, false);
    st.inline = true;
    st.products = ProductsUse::Reads;
    st.prep = Some(Box::new(move |log: &Path, _: &mut Command, out: &mut dyn std::io::Write| {
        native_runner(root, runner, native_lock, log, out).is_ok()
    }));
    st
}

/// The native pass's runner, made once (`pass2::prepare`, under the tree's native-pass lock, held in `native_lock` to
/// the end of the run) by whichever step asks first (the set-up step, which every native step needs); `Err` once it
/// failed (logged to `log` by the step that made it).
pub(super) fn native_runner(
    root: &Path,
    runner: &Runner,
    native_lock: &NativeLock,
    log: &Path,
    out: &mut dyn std::io::Write,
) -> Result<String, ()> {
    runner
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .get_or_insert_with(|| {
            let made = crate::pass2::lock(root).and_then(|held| {
                *native_lock.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(held);
                crate::pass2::prepare(root)
            });
            let value = made.as_ref().ok().cloned();
            check_into(log, NATIVE_SETUP_LABEL, made.map(|_| ()), out).ok().and(value).ok_or(())
        })
        .clone()
}

/// what an xtask command of a selection needs before it may start beside the other steps.
#[derive(Debug, PartialEq, Clone, Copy)]
pub(super) enum CmdNeed {
    /// Nothing: the FULL gate runs it before the products build (`precheck::CHEAP_STEPS`), and it writes nothing
    /// another step reads.
    Nothing,
    /// The products built: `static` reads them when they exist (`align`, `partial-write`), so not while they are
    /// being written; it writes nothing another step reads.
    Products,
    /// It is the products build (`so`): the run's products step runs it ([`builds_products`]), once.
    Builds,
    /// Not known to be safe beside other steps (it may write the products or run programs on them): it runs after
    /// every step has ended, one after the other, as before.
    Tail,
}

/// [`CmdNeed`] of an xtask command line `c` of `Selection::xtask_cmds`.
pub(super) fn cmd_need(c: &str) -> CmdNeed {
    let mut words = c.split_whitespace();
    let (name, check) = (words.next().unwrap_or(""), words.next() == Some("--check"));
    match name {
        "fuzz-check" if c == "fuzz-check" => CmdNeed::Nothing,
        "tables" | "math-gen" | "kernel-index" | "remez" if check => CmdNeed::Nothing,
        "static" if c == "static" => CmdNeed::Products,
        "so" if c == "so" => CmdNeed::Builds,
        _ => CmdNeed::Tail,
    }
}

/// The products build ([`products_command`]), the step that writes the products.
pub(super) fn products_step<'a>(root: &Path, cargo: &str, overlap: bool) -> RunStep<'a> {
    let mut s = RunStep::new("products (cargo xtask so)", products_command(root, cargo, overlap), None, false);
    s.products = ProductsUse::Writes;
    s
}

/// The xtask commands `cmds` of a selection ([`cmd_need`]): the steps that run beside the others, each with what it
/// does with the products, and the serial tail (in `cmds`' order), run after every step. A reader of the products
/// joins the tail when the tail holds a command, which may write them. A [`CmdNeed::Builds`] command is the
/// products step and gets none of its own.
pub(super) fn command_steps<'a, 'c>(
    cmds: &'c BTreeSet<String>,
    cargo: &str,
    overlap: bool,
) -> (Vec<RunStep<'a>>, Vec<&'c String>) {
    let tail_writes = cmds.iter().any(|c| cmd_need(c) == CmdNeed::Tail);
    let (mut steps, mut tail) = (Vec::new(), Vec::new());
    for c in cmds {
        let products = match cmd_need(c) {
            CmdNeed::Builds => continue,
            CmdNeed::Nothing => ProductsUse::None,
            CmdNeed::Products if !tail_writes => ProductsUse::Reads,
            CmdNeed::Products | CmdNeed::Tail => {
                tail.push(c);
                continue;
            }
        };
        // A command may carry its flags (`math-gen --check`).
        let mut cmd = Command::new(if overlap { "/proc/self/exe" } else { cargo });
        if !overlap {
            cmd.arg("xtask");
        }
        cmd.args(c.split_whitespace());
        let mut s = RunStep::new(&format!("cargo xtask {c}"), cmd, None, false);
        s.products = products;
        steps.push(s);
    }
    (steps, tail)
}

/// The text of the last step labelled `label` in the run's log text `log`: from its `== <label>` line to the next
/// step's.
pub(super) fn step_text(log: &str, label: &str) -> String {
    let head = format!("== {label}\n");
    let line_start = |&i: &usize| i == 0 || log[..i].ends_with('\n');
    let Some(at) = log.rmatch_indices(head.as_str()).map(|(i, _)| i).find(line_start) else { return String::new() };
    let body = &log[at + head.len()..];
    body[..body.find("\n== ").map_or(body.len(), |e| e + 1)].to_string()
}

/// GATE-BOUNDED-PARALLEL: the label of the xtask tests that run no products.
pub(super) const XTASK_BESIDE_LABEL: &str = "xtask tests that run no products";

/// GATE-BOUNDED-PARALLEL: the memory the products build and the xtask tests take side by side, with headroom. Measured
/// on a Zen 1 host, 60 vCPU, from cold products (`anon` of the gate's cgroup, page cache left out): the xtask tests
/// 0.47 GiB and the products build 1.85 GiB one after the other, 2.32 GiB together; 6 GiB leaves 2.5x headroom and
/// fits the gate's 16 GiB limit. The side-by-side peak is in the record.
pub(super) const SIDE_BY_SIDE_BYTES: u64 = 6 << 30;

/// The two `cargo test -p xtask` commands of a run that builds the products (GATE-BOUNDED-PARALLEL): the unit tests
/// (`--bins`) with every integration target that runs no products, and the integration targets that do
/// ([`names_products`], the rule that decides whether a selection builds the products at all), which must see the
/// fresh ones. The second is empty when no target runs products. `Repo::load` keeps no xtask targets (the xtask tests
/// run whole), so the targets are listed here by cargo's own rule (`tests/*.rs`, `tests/*/main.rs`; xtask's manifest
/// declares none): a target missed here would not run at all.
/// AFFECTED-LAYOUT-ROWS-2: the unit tests that read products ([`product_unit_tests`]) are skipped by name in the
/// first command and run by the same names in the third (`--bins` only; empty when there are none), so each unit test
/// runs exactly once. A name is a substring filter for libtest; an integration target whose text holds one of the
/// names goes to the second command, which runs unfiltered, so the skip drops none of its tests.
pub(super) fn xtask_test_split(root: &Path) -> (Vec<String>, Vec<String>, Vec<String>) {
    let units = product_unit_tests(root);
    let mut beside: Vec<String> = ["test", "-p", "xtask", "--bins"].map(String::from).to_vec();
    let mut after: Vec<String> = Vec::new();
    for p in sorted_dir(&root.join("xtask").join("tests")) {
        let (name, text) = if p.is_dir() {
            if !p.join("main.rs").exists() {
                continue;
            }
            let mut all = Vec::new();
            files_under(&p, &["rs"], &mut all);
            (p.file_name(), all.iter().map(|f| read(f)).collect::<Vec<_>>().join("\n"))
        } else if p.extension().is_some_and(|e| e == "rs") {
            (p.file_stem(), read(&p))
        } else {
            continue;
        };
        let runs_products = names_products(&text) || units.iter().any(|u| text.contains(u.as_str()));
        let into = if runs_products { &mut after } else { &mut beside };
        into.extend(["--test".to_string(), name.and_then(|s| s.to_str()).unwrap_or_default().to_string()]);
    }
    if !after.is_empty() {
        after.splice(0..0, ["test", "-p", "xtask"].map(String::from));
    }
    let mut units_after = Vec::new();
    if !units.is_empty() {
        beside.push("--".into());
        for u in &units {
            beside.extend(["--skip".to_string(), u.clone()]);
        }
        units_after.extend(["test", "-p", "xtask", "--bins", "--"].map(String::from));
        units_after.extend(units);
    }
    (beside, after, units_after)
}

/// PLANTS-PRODUCTS-ONCE: may the unit tests of package `krate` that libtest's `filters` select (none: all; `exact`:
/// whole paths) read the products, by the rules the gate orders its steps with? xtask: a test of
/// [`product_unit_tests`] may be selected ([`filter_may_select`]). Another package: a source under its `src/` names
/// them ([`first_pass_split`]'s rule). An unknown or unnamed package: may.
pub fn unit_tests_may_read_products(root: &Path, repo: &Repo, krate: Option<&str>, filters: &[String], exact: bool) -> bool {
    match krate {
        Some("xtask") => product_unit_tests_at(root).iter().any(|(segs, name)| filters.is_empty() || filters.iter().any(|f| filter_may_select(f, segs, name, exact))),
        Some(c) => repo.crates.iter().find(|k| k.name == c).is_none_or(|k| {
            let mut all = Vec::new();
            files_under(&root.join(&k.dir).join("src"), &["rs"], &mut all);
            all.is_empty() || all.iter().any(|f| names_products(&read(f)))
        }),
        None => true,
    }
}

/// AFFECTED-LAYOUT-ROWS-2: the names of the xtask unit tests (functions under `xtask/src` with the test attribute)
/// that may read products: the text from one test attribute to the next (or the file's end, so a helper after the
/// last test counts for it) joins a products path (a `join` of `target/niji…` or of `niji`; this doc spells neither
/// as code, since the scan reads this file too). Beside the products build such a test sees
/// a half-written set (the manifest lint test saw `libc.so.6` and no locale sources). A test that reaches the
/// products only through a helper elsewhere is not seen; the rule reads text, like [`names_products`].
pub(super) fn product_unit_tests(root: &Path) -> Vec<String> {
    let names: BTreeSet<String> = product_unit_tests_at(root).into_iter().map(|(_, name)| name).collect();
    names.into_iter().collect()
}

/// [`product_unit_tests`] with, for each test, the module names its libtest path may hold (PLANTS-PRODUCTS-ONCE): its
/// file's path under `xtask/src` after `modules` (without `.rs`; `main`, `lib` and `mod` name no module) and every
/// identifier after a `mod ` in the file (its inline modules, such as `tests`).
pub(super) fn product_unit_tests_at(root: &Path) -> Vec<(Vec<String>, String)> {
    let src = root.join("xtask").join("src");
    let mut files = Vec::new();
    files_under(&src, &["rs"], &mut files);
    files.sort();
    let ident = |s: &str| -> String { s.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect() };
    let mut out = Vec::new();
    for f in files {
        let text = read(&f);
        let mut segs: Vec<String> = f.strip_prefix(&src).unwrap_or(&f).with_extension("").components().filter_map(|c| c.as_os_str().to_str()).map(String::from).collect();
        if segs.last().is_some_and(|s| ["main", "lib", "mod"].contains(&s.as_str())) {
            segs.pop();
        }
        if !segs.is_empty() {
            // main.rs declares every other module inside `modules` (xtask/build.rs).
            segs.insert(0, "modules".to_string());
        }
        segs.extend(text.split("mod ").skip(1).map(ident).filter(|s| !s.is_empty()));
        for seg in text.split("#[test]").skip(1) {
            let Some(at) = seg.find("fn ") else { continue };
            let name = ident(&seg[at + 3..]);
            if !name.is_empty() && (seg.contains("join(\"target/niji") || seg.contains("join(\"niji\")")) {
                out.push((segs.clone(), name));
            }
        }
    }
    out
}

/// PLANTS-PRODUCTS-ONCE: whether libtest's name filter `f` may select a test called `name` whose path's module names are
/// all among `segs`. libtest selects a test whose whole path (`a::tests::name`) contains `f`, or with `--exact` equals
/// it; the order of the modules and which of `segs` the path holds are not known here, so this over-approximates: a
/// filter without `::` lies within one name; one with `::` starts in a name's tail, ends in a name's head and has
/// whole names between; a stray `:` may match anywhere.
pub(crate) fn filter_may_select(f: &str, segs: &[String], name: &str, exact: bool) -> bool {
    let pieces: Vec<&str> = f.split("::").collect();
    if pieces.iter().any(|p| p.contains(':')) {
        return true;
    }
    let names = || segs.iter().map(String::as_str).chain(std::iter::once(name));
    let (first, last) = (pieces[0], pieces[pieces.len() - 1]);
    let middle = if pieces.len() > 2 { &pieces[1..pieces.len() - 1] } else { &[][..] };
    if exact {
        return last == name && pieces[..pieces.len() - 1].iter().all(|p| segs.iter().any(|s| s == p));
    }
    if pieces.len() == 1 {
        return names().any(|s| s.contains(first));
    }
    names().any(|s| s.ends_with(first)) && names().any(|s| s.starts_with(last)) && middle.iter().all(|p| names().any(|s| s == *p))
}

/// The memory this process may use (bytes): the smallest `memory.max` of its cgroup (v2) and the cgroups above it, and
/// the host's `MemTotal`; `None` when neither can be read.
pub(super) fn memory_room() -> Option<u64> {
    let read = |p: &str| fs::read_to_string(p).ok();
    let limit = read("/proc/self/cgroup").and_then(|c| cgroup_limit(&c, &read));
    let total = read("/proc/meminfo").and_then(|m| m.lines().find_map(|l| l.strip_prefix("MemTotal:")).and_then(|v| v.trim().strip_suffix("kB")).and_then(|v| v.trim().parse::<u64>().ok())).map(|k| k * 1024);
    match (limit, total) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    }
}

/// The smallest `memory.max` on the path of the cgroup v2 line `0::<path>` of `/proc/self/cgroup`, read through `read`
/// (`max`, a missing file or another hierarchy: no limit there).
pub(super) fn cgroup_limit(proc_self_cgroup: &str, read: &dyn Fn(&str) -> Option<String>) -> Option<u64> {
    const ROOT: &str = "/sys/fs/cgroup";
    let path = proc_self_cgroup.lines().find_map(|l| l.strip_prefix("0::"))?.trim().trim_end_matches('/');
    if !path.is_empty() && !path.starts_with('/') {
        return None;
    }
    let mut dir = format!("{ROOT}{path}");
    let mut min: Option<u64> = None;
    loop {
        if let Some(v) = read(&format!("{dir}/memory.max")).and_then(|s| s.trim().parse::<u64>().ok()) {
            min = Some(min.map_or(v, |m| m.min(v)));
        }
        if dir.len() <= ROOT.len() {
            return min;
        }
        dir.truncate(dir.rfind('/').unwrap_or(0));
    }
}

/// AFFECTED-LAYOUT-ROWS-2: the memory one step of a bounded run takes, with headroom: half of
/// [`SIDE_BY_SIDE_BYTES`] (the products build, the largest step measured, 1.85 GiB from cold products).
pub(super) const STEP_BYTES: u64 = SIDE_BY_SIDE_BYTES / 2;

/// AFFECTED-LAYOUT-ROWS-2: the free CPUs a step beside others needs: the CI slot (12 CPUs) the gate's test
/// threads were measured on (GATE-TEST-THREADS, `nextest::test_threads`).
pub(super) const STEP_CPUS: usize = 12;

/// AFFECTED-LAYOUT-ROWS-2: the directory (under `target/`) of each step's own log in a bounded run; each log is
/// appended to the run's log when the step's turn comes, and kept.
pub(super) const STEP_LOGS: &str = "affected-steps";

/// How many steps of a run go at a time (GATE-BOUNDED-PARALLEL, AFFECTED-LAYOUT-ROWS-2), and why, for the run's
/// note: one when `room` (bytes) is below [`SIDE_BY_SIDE_BYTES`] or unknown; else as many [`STEP_BYTES`] as fit
/// in `room`, and no more than one per [`STEP_CPUS`] free CPUs, but at least two (the products build beside the
/// xtask tests, as before). Free: the run's own `cpus` (its affinity or quota), at most the `host`'s free CPUs
/// ([`host_free_cpus`]: online CPUs minus the one-minute load, which counts the whole host; unknown: none free).
pub(super) fn step_slots(room: Option<u64>, cpus: usize, host: Option<usize>) -> (usize, String) {
    let gib = |b: u64| format!("{:.1} GiB", b as f64 / (1u64 << 30) as f64);
    match room {
        Some(r) if r >= SIDE_BY_SIDE_BYTES => {
            let free = host.map_or(0, |h| h.min(cpus));
            let n = ((r / STEP_BYTES) as usize).min((free / STEP_CPUS).max(2));
            (n, format!("up to {n} steps at a time ({} of memory, {} a step; {free} of the run's {cpus} CPUs free on the host, {STEP_CPUS} a step, at least two)", gib(r), gib(STEP_BYTES)))
        }
        Some(r) => (1, format!("one step at a time ({} of memory, two side by side need {})", gib(r), gib(SIDE_BY_SIDE_BYTES))),
        None => (1, "one step at a time (the memory limit cannot be read)".into()),
    }
}

/// This process's image as a path a child can run, also through `nice` (proc(5) `/proc/<pid>/exe`): it names the
/// running binary even while cargo replaces `target/debug/xtask`. `/proc/self/exe` would name the image of the
/// process that resolves it, which under `nice` is `nice` itself.
pub(super) fn own_image() -> PathBuf {
    PathBuf::from(format!("/proc/{}/exe", std::process::id()))
}

/// What process `pid` runs under that its tests can observe, a gate step inherits and the host never changes on a
/// running job: its nice value, real-time priority and scheduling policy (`/proc/<pid>/stat` fields 19, 40 and 41)
/// and its cgroup (`/proc/<pid>/cgroup`); proc(5). CPU affinity is not one: the host may re-pin a running job's
/// processes one at a time (D-X.267).
pub(super) fn process_conditions(pid: u32) -> Result<Vec<(&'static str, String)>, String> {
    let file = |f: &str| fs::read_to_string(format!("/proc/{pid}/{f}")).map_err(|e| format!("/proc/{pid}/{f}: {e}"));
    let stat = file("stat")?;
    // Field 3 on: after the command name, which may hold spaces and parentheses.
    let fields: Vec<&str> = stat.rsplit_once(") ").map_or(Vec::new(), |(_, r)| r.split(' ').collect());
    let field = |n: usize| fields.get(n - 3).map(|s| s.to_string()).ok_or(format!("/proc/{pid}/stat: no field {n}"));
    let cgroup = file("cgroup")?.trim().to_string();
    let (nice, rt, policy) = (field(19)?, field(40)?, field(41)?);
    Ok(vec![("nice", nice), ("real-time priority", rt), ("scheduling policy", policy), ("cgroup", cgroup)])
}

/// `Err` naming each condition of step `step` (`own`) that is not its gate's (`gate`), both [`process_conditions`].
pub(super) fn conditions_differ(step: &str, own: &[(&str, String)], gate: &[(&str, String)]) -> Result<(), String> {
    let differ = own.iter().zip(gate).filter(|(a, b)| a != b);
    let diff: Vec<String> = differ.map(|((k, a), (_, b))| format!("{k} {a} (the gate's {b})")).collect();
    if diff.is_empty() {
        return Ok(());
    }
    Err(format!(
        "step {step} runs libniji's tests or processes under other conditions than its gate: {}. Run it as the \
         gate's own child (no nice, chrt or other cgroup), or list it in LOW_PRIORITY_STEPS if it runs no \
         test (D-X.267)",
        diff.join(", ")
    ))
}

/// Whether this process (gate step `step`) runs under its parent's conditions ([`process_conditions`]): the parent
/// is the gate (`affected`'s run, or `cargo` for `cargo xtask test`).
pub(crate) fn same_conditions_as_parent(step: &str) -> Result<(), String> {
    let parent = process_conditions(std::os::unix::process::parent_id())?;
    conditions_differ(step, &process_conditions(std::process::id())?, &parent)
}

/// The label of the escalated FULL run's workspace clippy step.
pub(super) const CLIPPY_LABEL: &str = "clippy --workspace";

/// The escalated FULL run's steps after the prechecks: `cargo xtask test`'s steps ([`crate::GATE_STEPS`], each as
/// `cargo xtask test-step <name>` of this binary), the workspace clippy and the validation self-tests, each after
/// what it needs. The workspace test build goes beside the products build (the products' cargo builds use target
/// directories of their own); the first pass after both; every other step that runs or reads products after the
/// products. `cheap`: the cheap steps first, everything after them; `long`: the long sweeps too. `beside` (more than
/// one step at a time): the steps that run no test ([`crate::low_priority_step`]) run at nice 19, so they take the
/// CPUs the others leave idle; every other step runs at the gate's priority, as in the serial gate, and keeps its own
/// test threads. `exe` is the program each step runs ([`own_image`] in the gate).
pub(super) fn full_plan<'a>(exe: &Path, cheap: bool, long: bool, beside: bool) -> Vec<RunStep<'a>> {
    let mut steps: Vec<RunStep<'a>> = Vec::new();
    let mut add = |label: &str, args: &[&str], after: Vec<usize>| {
        let niced = beside && args.get(1).is_some_and(|s| crate::low_priority_step(s));
        let mut cmd = Command::new(if niced { Path::new("nice") } else { exe });
        if niced {
            cmd.args(["-n".as_ref(), "19".as_ref(), exe.as_os_str()]);
        }
        cmd.args(args);
        let mut s = RunStep::new(label, cmd, None, false);
        s.after = after;
        s.needs_ok = true;
        steps.push(s);
        steps.len() - 1
    };
    let first = cheap.then(|| add("cargo xtask test-step cheap", &["test-step", "cheap"], Vec::new()));
    let base: Vec<usize> = first.into_iter().collect();
    let with = |more: &[usize]| base.iter().chain(more).copied().collect::<Vec<usize>>();
    let products = add("cargo xtask test-step products", &["test-step", "products"], with(&[]));
    let build = add("cargo xtask test-step tests-build", &["test-step", "tests-build"], with(&[]));
    add(CLIPPY_LABEL, &["test-step", "clippy-workspace"], with(&[]));
    // After the products, as in the serial gate: a self-test may read them (the loader proof reads libniji's ld.so).
    for s in VALIDATION_SELF_TESTS {
        add(&format!("validation self-test {s}"), &["test-step", s], with(&[products]));
    }
    for name in crate::GATE_STEPS.iter().filter(|n| **n != "products" && (long || **n != "long-sweeps")) {
        let label = format!("cargo xtask test-step {name}");
        let args = ["test-step", name];
        match *name {
            // The native pass runs copies of the first pass's test binaries.
            "tests" | "tests-native" => add(&label, &args, with(&[products, build])),
            // A report, from the sources only.
            "status" => add(&label, &args, with(&[])),
            _ => add(&label, &args, with(&[products])),
        };
    }
    steps
}

/// The section of `step_out`'s log `text` that step `label` wrote: from its `== <label>` line to the next step's.
pub(super) fn log_section<'t>(text: &'t str, label: &str) -> &'t str {
    let head = format!("== {label}\n");
    let Some(at) = text.find(&head).filter(|&i| i == 0 || text[..i].ends_with('\n')) else { return "" };
    let rest = &text[at + head.len()..];
    &rest[..rest.find("\n== ").map_or(rest.len(), |i| i + 1)]
}

/// The host's CPUs not taken by its load: the `cpuN` lines of `/proc/stat` text `stat` (online CPUs) minus the
/// one-minute load average of `/proc/loadavg` text `loadavg`, rounded up. `None` when either cannot be read.
pub(super) fn host_free_cpus(stat: &str, loadavg: &str) -> Option<usize> {
    let online = stat.lines().filter(|l| l.strip_prefix("cpu").is_some_and(|n| n.starts_with(|c: char| c.is_ascii_digit()))).count();
    let load: f64 = loadavg.split_whitespace().next()?.parse().ok()?;
    (online > 0 && load.is_finite()).then(|| online.saturating_sub(load.max(0.0).ceil() as usize))
}

/// The binaries of the nextest test groups (`.config/nextest.toml` text `config`): the names of every
/// `binary(=<name>)` of an override with a `test-group`, and `<package>::<binary>` of every `binary_id(<package>::<binary>)`
/// (an area binary of niji-products, whole). `None` when a grouped override's filter is anything else (a `test(...)`, a
/// pattern, an `&`): then no test step may run beside another test step that could hold a group.
pub(super) fn test_group_binaries(config: &str) -> Option<BTreeSet<String>> {
    let mut names = BTreeSet::new();
    for block in config.split("[[").skip(1) {
        if !block.lines().any(|l| l.trim_start().starts_with("test-group")) {
            continue;
        }
        // The `filter = ...` key at the start of a line (a comment may name the word).
        let at = block.match_indices("filter").map(|(i, _)| i).find(|&i| i == 0 || block[..i].ends_with('\n'))?;
        let filter = block[at + "filter".len()..].trim_start().strip_prefix('=')?.trim_start();
        let (q, rest) = if let Some(r) = filter.strip_prefix("\"\"\"") { ("\"\"\"", r) } else { ("\"", filter.strip_prefix('"')?) };
        for part in rest.split_once(q)?.0.split('|') {
            let part = part.trim();
            let name = match part.strip_prefix("binary_id(") {
                Some(id) => id.strip_suffix(')')?,
                None => part.strip_prefix("binary(=")?.strip_suffix(')')?,
            };
            let plain = |n: &str| !n.is_empty() && n.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-');
            let ok = match name.split_once("::") {
                Some((p, b)) => part.starts_with("binary_id(") && plain(p) && plain(b),
                None => part.starts_with("binary(=") && plain(name),
            };
            if !ok {
                return None;
            }
            names.insert(name.to_string());
        }
    }
    Some(names)
}

/// Whether a step of crate `c` (its unit tests when `lib`, its targets `ts`) runs a binary of a test group
/// (`grouped`, [`test_group_binaries`]; `None`: any test step may). A target is in it by its binary's name or its
/// `<package>::<binary>` (a module of an area binary: the area's).
pub(super) fn in_test_group(grouped: Option<&BTreeSet<String>>, c: &str, lib: bool, ts: &[&str]) -> bool {
    grouped.is_none_or(|g| {
        (lib && g.contains(&c.replace('-', "_")))
            || ts.iter().any(|t| {
                let l = crate::products_area::locate(c, t);
                g.contains(&l.binary) || g.contains(&format!("{}::{}", l.package, l.binary))
            })
    })
}

/// Crate `c`'s first-pass selection (targets `ts`, its unit tests when `lib`) split by what may run before the
/// products are built: `(targets, unit tests)` that run no products, then those that may. A target runs none when
/// the repository knows it and it does not name them (`Target::products`, the rule that builds the products for
/// it); the unit tests when no source under the crate's `src/` names them ([`names_products`]). Unknown: may.
pub(super) fn first_pass_split<'a>(repo: &Repo, root: &Path, c: &str, ts: &[&'a str], lib: bool) -> (Vec<&'a str>, bool, Vec<&'a str>, bool) {
    let (early, late): (Vec<&str>, Vec<&str>) = ts.iter().partition(|t| repo.targets.iter().any(|x| x.krate == c && x.name == **t && !x.products));
    let lib_early = lib
        && repo.crates.iter().find(|k| k.name == c).is_some_and(|k| {
            let mut all = Vec::new();
            files_under(&root.join(&k.dir).join("src"), &["rs"], &mut all);
            !all.is_empty() && !all.iter().any(|f| names_products(&read(f)))
        });
    (early, lib_early, late, lib && !lib_early)
}

/// A step of a bounded run ([`run_steps`]).
pub(super) struct RunStep<'a> {
    pub(super) label: String,
    pub(super) cmd: Command,
    /// The test crate (`step_out`: its failures are named by it, and a "no tests to run" step is skipped).
    pub(super) krate: Option<String>,
    /// A skipped step is counted apart (the crates' passes); otherwise it is a failure (the xtask tests).
    pub(super) skip_ok: bool,
    /// The earlier steps (indices) that must have ended before this one starts.
    pub(super) after: Vec<usize>,
    /// It runs a binary of a nextest test group: two such steps never run at once (a group orders its tests
    /// within one nextest run only).
    pub(super) group: bool,
    /// It runs tests: beside other steps it gets its share of the test threads ([`share_test_threads`]).
    pub(super) tests: bool,
    /// Run first, in the step's turn, with the step's log and console: false = the step failed (and was logged).
    pub(super) prep: Option<Prep<'a>>,
    /// It runs only when every step it needs ended ok; else it is reported not run (and fails the run).
    pub(super) needs_ok: bool,
    /// the prep is the whole step (work done in this process, the native pass set-up); `cmd`
    /// is not run.
    pub(super) inline: bool,
    /// What it does with the products: the waits between readers and writers come from this ([`wire_products`]).
    pub(super) products: ProductsUse,
}

/// What a step does with the products (`target/niji`).
#[derive(Debug, PartialEq, Clone, Copy)]
pub(super) enum ProductsUse {
    None,
    /// It reads them: it starts when every step that writes them has ended.
    Reads,
    /// It writes them: it starts when every earlier step that writes them has ended.
    Writes,
}

/// Add the waits the steps' [`ProductsUse`] imply: a reader after every writer, a writer after every earlier writer.
/// A reader placed before a writer then waits for a later step, which `run_steps` fails loudly.
pub(super) fn wire_products(steps: &mut [RunStep<'_>]) {
    let writers: Vec<usize> = (0..steps.len()).filter(|&i| steps[i].products == ProductsUse::Writes).collect();
    for (i, s) in steps.iter_mut().enumerate() {
        let need = match s.products {
            ProductsUse::None => continue,
            ProductsUse::Reads => writers.iter().copied().filter(|&w| w != i).collect::<Vec<_>>(),
            ProductsUse::Writes => writers.iter().copied().filter(|&w| w < i).collect(),
        };
        for w in need {
            if !s.after.contains(&w) {
                s.after.push(w);
            }
        }
    }
}

pub(super) type Prep<'a> = Box<dyn FnOnce(&Path, &mut Command, &mut dyn std::io::Write) -> bool + Send + 'a>;

impl RunStep<'_> {
    pub(super) fn new(label: &str, cmd: Command, krate: Option<&str>, skip_ok: bool) -> Self {
        let (label, krate) = (label.to_string(), krate.map(String::from));
        let (after, group, tests, prep, inline, products) = (Vec::new(), false, false, None, false, ProductsUse::None);
        RunStep { label, cmd, krate, skip_ok, after, group, tests, prep, inline, products, needs_ok: false }
    }
}

/// A step running `cargo <args>` over the xtask tests, a reader of the products the run builds when `reads_built`.
/// TRANSCRIPTS-SKIP-NO-ICONV (D-X.197): such a step carries [`crate::nextest::PRODUCTS_BUILT`], so an xtask test
/// that finds a product missing fails rather than skips; any other step has it removed (it may run beside the build,
/// on a half-written set).
pub(super) fn xtask_test_step<'a>(cargo: &str, label: &str, args: &[String], reads_built: bool) -> RunStep<'a> {
    let mut cmd = Command::new(cargo);
    cmd.args(args);
    let built = crate::nextest::PRODUCTS_BUILT;
    if reads_built {
        cmd.env(built.0, built.1);
    } else {
        cmd.env_remove(built.0);
    }
    let mut s = RunStep::new(label, cmd, Some("xtask"), false);
    s.tests = true;
    if reads_built {
        s.products = ProductsUse::Reads;
    }
    s
}

/// Like [`check_logged`], the console line written to `out`.
pub(super) fn check_into(log: &Path, label: &str, r: Result<(), String>, out: &mut dyn std::io::Write) -> Result<(), ()> {
    match r {
        Ok(()) => {
            let _ = writeln!(out, "  ok    {label}");
            Ok(())
        }
        Err(e) => {
            let _ = writeln!(out, "  FAIL  {label}: {e}");
            log_step_failed(log, label, &e);
            Err(())
        }
    }
}

/// When step `s` runs only after steps that ended ok ([`RunStep::needs_ok`]): the first step it needs that failed in
/// `outcomes` (`meta`: the steps' labels), as the reason it does not run.
pub(super) fn failed_need(s: &RunStep<'_>, outcomes: &[Outcome], meta: &[(String, bool)]) -> Option<String> {
    let d = s.after.iter().find(|&&d| s.needs_ok && outcomes.get(d) == Some(&Outcome::Failed))?;
    Some(format!("it needs `{}`, which failed", meta[*d].0))
}

/// A step not run because a step it needs failed: its section in `log` and one console line, each saying why (not a
/// FAIL line: the failure is the other step's), and the run fails.
pub(super) fn not_run(log: &Path, label: &str, why: &str, out: &mut dyn std::io::Write) -> Outcome {
    use std::io::Write;
    let _ = fs::OpenOptions::new().create(true).append(true).open(log).and_then(|mut f| writeln!(f, "== {label}
not run: {why}"));
    let _ = writeln!(out, "  not run  {label}: {why}");
    Outcome::Failed
}

pub(super) fn run_one(root: &Path, log: &Path, s: &mut RunStep<'_>, out: &mut dyn std::io::Write) -> Outcome {
    if s.inline {
        // The step's log exists (its header), as a command step's does: `run_steps` appends it to the run's log.
        let header = fs::OpenOptions::new().create(true).append(true).open(log).and_then(|mut f| std::io::Write::write_all(&mut f, format!("== {}\n", s.label).as_bytes()));
        if let Err(e) = header {
            let _ = writeln!(out, "  FAIL  {}: cannot write {}: {e}", s.label, log.display());
            return Outcome::Failed;
        }
    }
    if let Some(prep) = s.prep.take()
        && !prep(log, &mut s.cmd, out) {
            return Outcome::Failed;
        }
    if s.inline {
        return Outcome::Ok;
    }
    step_out(root, log, &s.label, &mut s.cmd, s.krate.as_deref(), out)
}

/// The test threads of a step that runs beside others (`k` steps at once, more than one): its share of the `cpus`,
/// for nextest (`NEXTEST_TEST_THREADS`, [`crate::nextest::test_threads`] of the share) and `cargo test`
/// (`RUST_TEST_THREADS`), so the run's tests together take no more threads than one step alone. A count the
/// caller set is kept.
pub(super) fn share_test_threads(cmd: &mut Command, cpus: usize, k: usize) {
    if k <= 1 {
        return;
    }
    let share = (cpus / k).max(1);
    for (var, n) in [("NEXTEST_TEST_THREADS", crate::nextest::test_threads(share)), ("RUST_TEST_THREADS", share)] {
        if std::env::var_os(var).is_none() {
            cmd.env(var, n.to_string());
        }
    }
}

/// Whether step `i` of `waiting` may start now: not started, every step it needs ended, and no test-group step
/// running when it is one.
pub(super) fn may_start(waiting: &[Option<RunStep<'_>>], ended: &[bool], group_running: bool, i: usize) -> bool {
    waiting[i].as_ref().is_some_and(|s| s.after.iter().all(|&d| d < i && ended[d]) && !(s.group && group_running))
}

/// AFFECTED-LAYOUT-ROWS-2: run `steps` (each after the steps it names), up to `slots` at a time; returns each step's
/// label, outcome and `skip_ok`, in order. One slot: one after the other, into `log` and the console as they run.
/// More: each step writes its own log (`target/affected-steps/<n>.log`) and console text; when a step and every
/// step before it have ended, its console text is printed and its log appended to `log`, so the run reads as
/// one after the other, each step whole, with its own time. A step that names a later step (never built so) fails.
/// With more than one slot the steps that may start go longest chain first
/// ([`start_order`] of the recorded times, [`STEP_TIMES`]), not in their order; each step's time is recorded when the
/// run ends. Which steps run, and what each needs, is unchanged: only the order among the ready ones.
pub(super) fn run_steps(root: &Path, log: &Path, steps: Vec<RunStep<'_>>, slots: usize, cpus: usize) -> Vec<(String, Outcome, bool)> {
    use std::io::Write;
    let meta: Vec<(String, bool)> = steps.iter().map(|s| (s.label.clone(), s.skip_ok)).collect();
    let n = steps.len();
    let mut outcomes = vec![Outcome::Failed; n];
    let order = recorded_order(root, &steps);
    let mut took: Vec<Option<f64>> = vec![None; n];
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    if let Err(e) = super::memory::distrust_stopped_build(root, &cargo, &workspace_names(root)) {
        println!("  FAIL  {e}");
        log_step_failed(log, "distrust the stopped run's build", &e);
        return meta.into_iter().map(|(label, skip_ok)| (label, Outcome::Failed, skip_ok)).collect();
    }
    // Each step's memory: its measured peak with headroom, or the fallback (`memory::step_estimate`); a step starts
    // only when it fits the room beside the steps running (`memory::admits`).
    let room = memory_room();
    let peaks = super::memory::parse_peaks(&read(&root.join("target").join(super::memory::STEP_PEAKS)));
    let est: Vec<u64> = meta.iter().map(|(l, _)| super::memory::step_estimate(&peaks, &step_time_key(l))).collect();
    let mut reserved = 0u64;
    if slots <= 1 {
        for (i, mut s) in steps.into_iter().enumerate() {
            (outcomes[i], took[i]) = match failed_need(&s, &outcomes[..i], &meta) {
                Some(why) => (not_run(log, &s.label, &why, &mut std::io::stdout()), None),
                None => run_timed(root, log, &mut s, &mut std::io::stdout()),
            };
        }
    } else {
        let dir = root.join("target").join(STEP_LOGS);
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::create_dir_all(&dir);
        let side = |i: usize| dir.join(format!("{i:03}.log"));
        let mut waiting: Vec<Option<RunStep<'_>>> = steps.into_iter().map(Some).collect();
        let mut ended = vec![false; n];
        let mut consoles: Vec<Vec<u8>> = vec![Vec::new(); n];
        let (mut running, mut group_running, mut shown) = (0usize, false, 0usize);
        std::thread::scope(|sc| {
            let (tx, rx) = std::sync::mpsc::channel::<(usize, Outcome, Vec<u8>, bool, Option<f64>)>();
            while shown < n {
                for (k, &i) in order.iter().enumerate() {
                    if running >= slots {
                        break;
                    }
                    if !may_start(&waiting, &ended, group_running, i) || !super::memory::admits(reserved, est[i], room, running) {
                        continue;
                    }
                    let ready = order[k..].iter().filter(|&&j| may_start(&waiting, &ended, group_running, j));
                    let now = running + ready.count();
                    let Some(mut s) = waiting[i].take() else { continue };
                    if let Some(why) = failed_need(&s, &outcomes, &meta) {
                        outcomes[i] = not_run(&side(i), &s.label, &why, &mut consoles[i]);
                        ended[i] = true;
                        continue;
                    }
                    if s.tests {
                        share_test_threads(&mut s.cmd, cpus, slots.min(now));
                    }
                    running += 1;
                    reserved += est[i];
                    group_running |= s.group;
                    let (tx, own) = (tx.clone(), side(i));
                    sc.spawn(move || {
                        let mut console = Vec::new();
                        let (o, secs) = run_timed(root, &own, &mut s, &mut console);
                        let _ = tx.send((i, o, console, s.group, secs));
                    });
                }
                if running == 0 {
                    // Nothing runs and nothing may start: the steps left wait for one that cannot end first.
                    for (i, w) in waiting.iter_mut().enumerate() {
                        if let Some(s) = w.take() {
                            log_step_failed(&side(i), &s.label, "it waits for a step that does not come before it");
                            let _ = writeln!(&mut consoles[i], "  FAIL  {}: it waits for a step that does not come before it", s.label);
                            ended[i] = true;
                        }
                    }
                } else if let Ok((i, o, console, g, secs)) = rx.recv() {
                    running -= 1;
                    reserved -= est[i];
                    group_running &= !g;
                    ended[i] = true;
                    outcomes[i] = o;
                    consoles[i] = console;
                    took[i] = secs;
                }
                while shown < n && ended[shown] {
                    print!("{}", String::from_utf8_lossy(&consoles[shown]));
                    let appended = fs::read(side(shown)).and_then(|b| fs::OpenOptions::new().create(true).append(true).open(log)?.write_all(&b));
                    if let Err(e) = appended {
                        println!("        cannot append {} to {}: {e}", side(shown).display(), log.display());
                        log_step_failed(log, &meta[shown].0, &format!("its log {} was not appended: {e}", side(shown).display()));
                        outcomes[shown] = Outcome::Failed;
                    }
                    shown += 1;
                }
            }
        });
    }
    record_step_times(root, meta.iter().map(|(l, _)| l.as_str()), took);
    super::memory::record_peaks(root, step_time_key);
    super::memory::end_build(root);
    meta.into_iter().zip(outcomes).map(|((label, skip_ok), o)| (label, o, skip_ok)).collect()
}

/// The package names of the workspace's members (`Cargo.toml` `members`, each member's `name`).
fn workspace_names(root: &Path) -> Vec<String> {
    let top = read(&root.join("Cargo.toml"));
    let Some(list) = top.split_once("members").and_then(|(_, r)| r.split_once('[')).and_then(|(_, r)| r.split_once(']')).map(|(l, _)| l) else { return Vec::new() };
    list.split('"').skip(1).step_by(2).filter_map(|d| parse_manifest(&read(&root.join(d).join("Cargo.toml"))).0.into()).filter(|n: &String| !n.is_empty()).collect()
}

/// [`run_one`] and the seconds it took.
fn run_timed(root: &Path, log: &Path, s: &mut RunStep<'_>, out: &mut dyn std::io::Write) -> (Outcome, Option<f64>) {
    let t = Instant::now();
    let o = run_one(root, log, s, out);
    (o, Some(t.elapsed().as_secs_f64()))
}

/// The order in which the ready `steps` start: longest recorded chain first ([`STEP_TIMES`], [`start_order`]).
fn recorded_order(root: &Path, steps: &[RunStep<'_>]) -> Vec<usize> {
    let times = parse_step_times(&read(&root.join("target").join(STEP_TIMES)));
    let keys: Vec<String> = steps.iter().map(|s| step_time_key(&s.label)).collect();
    let after: Vec<Vec<usize>> = steps.iter().map(|s| s.after.clone()).collect();
    start_order(&chain_lengths(&after, &step_estimates(&keys, &times)))
}

/// Rewrite [`STEP_TIMES`] with the time each step of `labels` took (`took`, `None`: not run), the others' kept.
fn record_step_times<'l>(root: &Path, labels: impl Iterator<Item = &'l str>, took: Vec<Option<f64>>) {
    let file = root.join("target").join(STEP_TIMES);
    let mut times = parse_step_times(&read(&file));
    for (label, secs) in labels.zip(took) {
        if let Some(s) = secs {
            let key = step_time_key(label);
            times.insert(key, s);
        }
    }
    if let Err(e) = fs::write(&file, step_times_text(&times)) {
        let file = file.display();
        println!("note: the step times were not recorded in {file}: {e} (the next run orders its steps without them)");
    }
}

/// the file (under `target/`) of each step's last time in seconds, one `<seconds>\t<key>` line
/// per step label ([`step_time_key`]). A run reads it to order its steps ([`start_order`]) and rewrites it at its end.
pub(super) const STEP_TIMES: &str = "affected-step-times.tsv";

/// a step label as the times file keys it: each run of digits is one `#`, so a count in the
/// label (`conformance (167 programs)`) does not make it a step never timed.
pub(super) fn step_time_key(label: &str) -> String {
    let mut key = String::with_capacity(label.len());
    for c in label.chars() {
        if !c.is_ascii_digit() {
            key.push(c);
        } else if !key.ends_with('#') {
            key.push('#');
        }
    }
    key
}

/// the times file's text read into key → seconds; a line that is not `<seconds>\t<key>` with a
/// finite, non-negative number is left out (a damaged file orders by less, never fails the run).
pub(super) fn parse_step_times(text: &str) -> BTreeMap<String, f64> {
    text.lines()
        .filter_map(|l| {
            let (s, k) = l.split_once('\t')?;
            let s: f64 = s.parse().ok()?;
            (s.is_finite() && s >= 0.0 && !k.is_empty()).then(|| (k.to_string(), s))
        })
        .collect()
}

/// the times file's text of `times`, in key order.
pub(super) fn step_times_text(times: &BTreeMap<String, f64>) -> String {
    times.iter().map(|(k, s)| format!("{s:.1}\t{k}\n")).collect()
}

/// each step's expected seconds: its recorded time, or for a step never timed the mean of the
/// recorded times of this run's other steps (0 when none is recorded: then every chain ties and the steps go in
/// their order, as before the times were kept).
pub(super) fn step_estimates(keys: &[String], times: &BTreeMap<String, f64>) -> Vec<f64> {
    let known: Vec<f64> = keys.iter().filter_map(|k| times.get(k).copied()).collect();
    let mean = if known.is_empty() { 0.0 } else { known.iter().sum::<f64>() / known.len() as f64 };
    keys.iter().map(|k| times.get(k).copied().unwrap_or(mean)).collect()
}

/// each step's chain: its estimate plus the longest chain of the steps that need it (`after`:
/// the steps each one needs, all earlier, as [`run_steps`] requires; a later index is ignored here and fails there).
pub(super) fn chain_lengths(after: &[Vec<usize>], est: &[f64]) -> Vec<f64> {
    let n = after.len();
    let mut tail = vec![0.0f64; n];
    let mut chain = vec![0.0f64; n];
    for i in (0..n).rev() {
        chain[i] = est.get(i).copied().unwrap_or(0.0) + tail[i];
        for &d in after[i].iter().filter(|&&d| d < i) {
            tail[d] = tail[d].max(chain[i]);
        }
    }
    chain
}

/// the order in which ready steps are started: longest chain first, ties in step order.
pub(super) fn start_order(chain: &[f64]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..chain.len()).collect();
    order.sort_by(|&a, &b| chain[b].total_cmp(&chain[a]).then(a.cmp(&b)));
    order
}

/// Whether the selection runs on built products (`cargo xtask so` first): a conformance program, a products test, or
/// an xtask command that reads the products (`symgap`, `layout-check`, an example step).
/// Whether crate `c`'s selected targets `ts` (and unit tests) run again in the native and interposed passes:
/// `interpose` (a change in mem, rt, kernel, abi or boundary, or `--with-exports`) for every crate that links the
/// boundary; niji-boundary's always (AFFECTED-COVERAGE: its code is the products' code, so whatever selects its tests
/// reaches the products, and a test bug that showed only in a libniji process sat on next unseen by the direct tier);
/// niji's clause tests always (FREE-POISON-TESTS-2: their caller-owned blocks meet a poisoning heap only there).
pub(super) fn second_pass(interpose: bool, c: &str, ts: &[&str]) -> bool {
    let selftest = ["niji", "niji-boundary", "niji-rt", "niji-math"];
    (interpose || c == "niji-boundary" || (c == "niji" && ts.iter().any(|t| t.ends_with("_clauses")))) && selftest.contains(&c)
}

/// The selected test targets `ts` of crate `c` that pass `pass` runs (0: the first, 1: native, 2: exports
/// interposed): the pure-Rust sweeps (`nextest::PASS0_ONLY`, #889) and the products targets but
/// `nextest::PASS2_PRODUCTS` (D-X.161) run in the first pass only; the interposed pass runs the suite's targets only.
pub(super) fn pass_targets<'a>(pass: usize, c: &str, ts: &[&'a str]) -> Vec<&'a str> {
    ts.iter().copied().filter(|t| pass == 0 || !crate::nextest::first_pass_only(c, t)).filter(|t| pass < 2 || crate::nextest::interposed(c, t)).collect()
}

/// The nextest filter of pass `pass` over crate `c`'s targets `ts`: the native pass leaves out the
/// products-table tests (D-X.259) and the later shards of `nextest::PASS2_SHARD0` (D-X.167), as the
/// gate's second pass does; the other passes, and a run without nextest (`cargo test` takes no
/// filterset), run every test.
pub(super) fn pass_filter(pass: usize, nextest: bool, c: &str, ts: &[&str]) -> Vec<String> {
    if pass == 1 && nextest {
        crate::nextest::pass2_filter(c, ts)
    } else {
        Vec::new()
    }
}

/// PRODUCTS-AREA-BINARIES: a step's filter arguments `filter` (`pass_filter`) narrowed to the area modules `keep`
/// (`products_area::cargo_selection`): one `-E` (nextest ORs several), or for `cargo test` the module prefixes as
/// libtest filters (which it ORs). `None`: unchanged.
pub(super) fn with_modules(filter: Vec<String>, nextest: bool, keep: Option<&[String]>) -> Vec<String> {
    let Some(keep) = keep else { return filter };
    let mods = crate::products_area::modules_filter(keep);
    match (nextest, filter.as_slice()) {
        (true, [e, expr]) if e == "-E" => vec!["-E".to_string(), format!("({expr}) & ({mods})")],
        (true, []) => vec!["-E".to_string(), mods],
        (true, _) => filter,
        (false, _) => std::iter::once("--".to_string()).chain(keep.iter().map(|m| format!("{m}::"))).collect(),
    }
}

/// Whether a run builds the products: the selection needs them ([`needs_products`]), a selected crate runs its native
/// pass (`second`), a selected command is the products build ([`CmdNeed::Builds`]), or the
/// selection runs the xtask tests and an xtask target runs products ([`xtask_test_split`]).
/// AFFECTED-LAYOUT-ROWS: an xtask-only change ran `xtask/tests/transcripts.rs` without them; on a role whose products
/// were cleared, its programs' loader was gone and every transcript failed with ENOENT (the AFFECTED-COVERAGE gap).
pub(super) fn builds_products(root: &Path, repo: &Repo, sel: &Selection, second: bool) -> bool {
    let so = sel.xtask_cmds.iter().any(|c| cmd_need(c) == CmdNeed::Builds);
    needs_products(repo, sel) || second || so || (sel.xtask_tests && !xtask_test_split(root).1.is_empty()) || {
        let (u, i) = narrowed_products(root, sel);
        u || i
    }
}

/// XTASK-RECORD-READERS: the label of the narrowed unit-test step (the step-time reports group by label).
pub(super) const XTASK_READERS_LABEL: &str = "xtask unit tests that read the changed files";

/// XTASK-RECORD-READERS: whether the narrowed xtask tests may read products: (the unit-test filters may select a
/// test of [`product_unit_tests_at`], a selected integration target runs products ([`xtask_test_split`])).
pub(super) fn narrowed_products(root: &Path, sel: &Selection) -> (bool, bool) {
    if !sel.xtask_narrowed() {
        return (false, false);
    }
    let r = &sel.xtask_readers;
    let units = !r.units.is_empty() && product_unit_tests_at(root).iter().any(|(segs, name)| r.units.keys().any(|f| filter_may_select(f, segs, name, false)));
    let after = xtask_test_split(root).1;
    let itests = r.itests.keys().any(|t| after.iter().any(|a| a == t));
    (units, itests)
}

pub(super) fn needs_products(repo: &Repo, sel: &Selection) -> bool {
    !sel.conf.is_empty()
        || sel.example_steps
        || sel.xtask_cmds.iter().any(|c| xtask_step_reads_products(c))
        || repo.targets.iter().any(|t| t.products && sel.tests.contains_key(&(t.krate.clone(), t.name.clone())))
}

/// The xtask commands whose step runs on built products: `symgap` and `layout-check` read them, and the example
/// steps (`native`, `rust-dylib`) link against them.
pub const PRODUCTS_XTASK_CMDS: &[&str] = &["symgap", LAYOUT_CHECK, "native", "rust-dylib"];

/// Whether the step `cargo xtask <cmd>` (`cmd` may carry its flags) runs on built products ([`PRODUCTS_XTASK_CMDS`]).
pub fn xtask_step_reads_products(cmd: &str) -> bool {
    cmd.split_whitespace().next().is_some_and(|c| PRODUCTS_XTASK_CMDS.contains(&c))
}

/// Whether `cargo xtask <words>` is a step a run starts without building products ([`needs_products`] leaves it out),
/// judged on the tree `file` reads: `static`, an audit command of [`XTASK_AUDITS`], or one check of `static` run by
/// its name. That last holds only when main.rs dispatches the name, with no other argument, to exactly the function
/// its module registers under that name in `STATIC_CHECKS` (`"<name>" => <module>::<f>(&root),` and `("<name>",
/// <f>),`). Anything else (another command, an argument) is not known to read none. A check of `static` that reads
/// products when they exist (`align`, `partial-write`) passes without them and prints a skip line, which `cargo xtask
/// plants` does not count as a catch.
pub fn xtask_step_reads_none(words: &[String], file: &dyn Fn(&str) -> Option<String>) -> bool {
    let [c] = words else { return false };
    if xtask_step_reads_products(c) || !crate::is_command(c) {
        return false;
    }
    if c == "static" || XTASK_AUDITS.iter().any(|(_, cmds)| cmds.contains(&c.as_str())) {
        return true;
    }
    let Some(main) = file("xtask/src/main.rs") else { return false };
    let head = format!("\"{c}\" => ");
    let mut calls = main.lines().filter_map(|l| l.trim().strip_prefix(&head)?.strip_suffix("(&root),"));
    let Some(call) = calls.next() else { return false };
    let Some((module, f)) = call.rsplit_once("::") else { return false };
    if module.contains("::") || !module.chars().all(|x| x.is_ascii_lowercase() || x.is_ascii_digit() || x == '_') {
        return false;
    }
    let src = file(&format!("xtask/src/{module}.rs")).or_else(|| file(&format!("xtask/src/{module}/mod.rs")));
    src.is_some_and(|t| registers_static_check(&t, c, f))
}

/// Whether module text `src` registers `f` under the name `c` in its `STATIC_CHECKS` list (`("<c>", <f>),`).
fn registers_static_check(src: &str, c: &str, f: &str) -> bool {
    let list = src.split("STATIC_CHECKS: &[(&str, crate::StaticCheck)] = &[").nth(1).and_then(|r| r.split("];").next());
    list.is_some_and(|list| list.lines().any(|l| l.trim() == format!("(\"{c}\", {f}),")))
}

/// The cargo target flag that runs a package's unit tests: `--lib`, or `--bins` for a bin-only package (xtask, which
/// a change to a crate it depends on reaches through `wide`), where `--lib` stops the build at once ("no library
/// targets found in package") and the gate went red without running a test (XTASK-AFFECTED-XTASK-TESTS, D-X.41).
/// An unknown package keeps `--lib`.
pub(super) fn unit_tests_flag(repo: &Repo, krate: &str) -> &'static str {
    if repo.crates.iter().any(|c| c.name == krate && !c.lib) { "--bins" } else { "--lib" }
}
