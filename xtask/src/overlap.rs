//! GATE-VARIANT-BUILD-OVERLAP: the train's later variant builds, run ahead beside the main nextest run.
//!
//! The steps after the main run (`test-sets`, the native pass's setup, the interposed suite, `native-examples`) each
//! build a variant the main run does not (other crate features, the prefixed interpreter). On a train whose change
//! touches the workspace crates they rebuild for minutes, one after another, while the main run's tail leaves most of
//! its test threads idle. [`Prebuild::start`] runs the same builds (`cargo test --no-run` with each step's own
//! arguments, the steps' `clippy`, native-examples' release example, the interpreter's cargo build) at nice 19
//! once nextest's build has ended (cargo's lock on the target directory is free). It changes only when the artefacts
//! exist: every later step still runs its own command, so a variant that does not build fails its step, and one built
//! ahead with other features is rebuilt by its step (cargo freshness). Output goes to `target/niji-prebuild.log`;
//! [`Prebuild::finish`] prints one line.
use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use std::os::unix::process::CommandExt;

/// The job count of each build run ahead: half the CPUs, so the two at a time (the chain and the interpreter) leave
/// the main run's tests their memory and threads. `-j` is not part of cargo's freshness: the step's build without it
/// finds the artefacts fresh.
pub fn jobs() -> String {
    std::thread::available_parallelism().map_or(1, |n| (n.get() / 2).max(1)).to_string()
}

/// The builds of the target directory's chain, in step order: `(what, command)`. Each is its step's own command with
/// `--no-run` and [`jobs`] added (`clippy` as the step runs it, with [`jobs`]), so the step then finds the artefacts
/// fresh.
pub fn plan(root: &Path, cargo: &str) -> Vec<(String, Result<Command, String>)> {
    let j = jobs();
    let mut v = Vec::new();
    for r in crate::coverage::RUNS {
        v.push((format!("test set {}", r.id()), r.command(root, cargo).map(|mut c| {
            c.args(["--no-run", "-j", &j]);
            c
        })));
    }
    let feat = ["--features".to_string(), crate::nextest::INTERPOSED_FEATURES.to_string()];
    match crate::nextest::interposed_runs(root) {
        Ok(runs) => {
            for sel in runs {
                let mut c = Command::new(cargo);
                crate::nextest::poison(&mut c).current_dir(root).args(["test", "--no-run", "-j", &j]).args(&sel).args(&feat);
                v.push((format!("interposed {}", sel.join(" ")), Ok(c)));
            }
        }
        Err(e) => v.push(("interposed".into(), Err(e))),
    }
    for f in crate::native_examples::CRATE_FEATURES {
        for args in crate::native_examples::crate_steps(f) {
            // `-j` right after the subcommand: clippy's arguments end with `-- -D warnings`.
            let mut c = Command::new(cargo);
            c.current_dir(root).arg(args[0]).args(["-j", &j]).args(&args[1..]);
            if args[0] == "test" {
                c.arg("--no-run");
            }
            v.push((format!("native-examples {} {f}", args[0]), Ok(c)));
        }
    }
    // native-examples' release build (GATE-VARIANT-BUILD-OVERLAP-2): its own command, `-j` after the subcommand.
    let z = crate::native_examples::SECURE_ZERO_BUILD;
    let mut c = Command::new(cargo);
    c.current_dir(root).arg(z[0]).args(["-j", &j]).args(&z[1..]);
    v.push(("native-examples secure_zero_codegen".into(), Ok(c)));
    v
}

/// The builds run ahead; dropping it stops them (their process groups) and waits for them.
pub struct Prebuild {
    root: PathBuf,
    cargo: String,
    stop: Arc<AtomicBool>,
    kids: Arc<Mutex<Vec<Child>>>,
    thread: Option<JoinHandle<(usize, Vec<String>)>>,
}

impl Prebuild {
    pub fn new(root: &Path, cargo: &str) -> Self {
        Prebuild { root: root.to_path_buf(), cargo: cargo.to_string(), stop: Arc::default(), kids: Arc::default(), thread: None }
    }

    /// Start the builds (once). Not niced (no `renice`): nothing runs ahead, the steps build as before.
    pub fn start(&mut self) {
        if self.thread.is_some() {
            return;
        }
        let (root, cargo, stop, kids) = (self.root.clone(), self.cargo.clone(), self.stop.clone(), self.kids.clone());
        self.thread = Some(std::thread::spawn(move || chain(&root, &cargo, &stop, &kids)));
    }

    /// Wait for the builds and print what ran ahead and what failed (their steps ran them again).
    pub fn finish(&mut self) {
        if let Some(h) = self.thread.take() {
            let (n, red) = h.join().unwrap_or((0, vec!["the prebuild thread panicked".into()]));
            println!("prebuild: {n} build(s) ahead of their steps; failed ahead: {} (log target/niji-prebuild.log)", if red.is_empty() { "none".into() } else { red.join(", ") });
        }
        reap(&self.kids);
    }
}

impl Drop for Prebuild {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Ok(mut k) = self.kids.lock() {
            // Only a child not yet reaped: a reaped one's process group id may belong to another process by now.
            for c in k.iter_mut().filter_map(|c| matches!(c.try_wait(), Ok(None)).then_some(c)) {
                let _ = Command::new("kill").args(["-TERM", "--", &format!("-{}", c.id())]).stderr(Stdio::null()).status();
            }
        }
        if let Some(h) = self.thread.take() {
            let _ = h.join();
        }
        reap(&self.kids);
    }
}

fn reap(kids: &Mutex<Vec<Child>>) {
    if let Ok(mut k) = kids.lock() {
        for c in k.iter_mut() {
            let _ = c.wait();
        }
        k.clear();
    }
}

/// This thread at nice 19 (its children inherit it), by its thread id from `/proc/thread-self`.
fn nice_this_thread() -> bool {
    let tid = std::fs::read_link("/proc/thread-self").ok().and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()));
    tid.is_some_and(|t| Command::new("renice").args(["-n", "19", "-p", &t]).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success()))
}

fn chain(root: &Path, cargo: &str, stop: &AtomicBool, kids: &Mutex<Vec<Child>>) -> (usize, Vec<String>) {
    if !nice_this_thread() {
        return (0, vec!["renice failed: nothing built ahead".into()]);
    }
    let Ok(log) = File::create(root.join("target/niji-prebuild.log")) else { return (0, vec!["no log file: nothing built ahead".into()]) };
    let spawn = |mut c: Command| -> Option<usize> {
        let out = log.try_clone().ok()?;
        let err = log.try_clone().ok()?;
        let child = c.stdin(Stdio::null()).stdout(out).stderr(err).process_group(0).spawn().ok()?;
        let mut k = kids.lock().ok()?;
        k.push(child);
        Some(k.len() - 1)
    };
    let (mut n, mut red) = (0, Vec::new());
    // The prefixed interpreter builds in a target directory of its own: beside the chain, not in it.
    let ld = crate::pass2::root_dir(root)
        .and_then(|p| crate::so::native_ld_cargo(root, &p))
        .ok()
        .and_then(|mut c| {
            c.args(["-j", &jobs()]);
            spawn(c)
        });
    for (what, c) in plan(root, cargo) {
        if stop.load(Ordering::SeqCst) {
            break;
        }
        let Some(i) = c.ok().and_then(spawn) else {
            red.push(what);
            continue;
        };
        n += 1;
        if !wait(kids, i, stop) {
            red.push(what);
        }
    }
    if let Some(i) = ld {
        n += 1;
        if !wait(kids, i, stop) {
            red.push("native ld".into());
        }
    }
    (n, red)
}

/// Wait for child `i` without holding the lock (a drop may stop it meanwhile): its success.
fn wait(kids: &Mutex<Vec<Child>>, i: usize, stop: &AtomicBool) -> bool {
    loop {
        let st = match kids.lock() {
            Ok(mut k) => k[i].try_wait(),
            Err(_) => return false,
        };
        match st {
            Ok(Some(s)) => return s.success(),
            Ok(None) if !stop.load(Ordering::SeqCst) => std::thread::sleep(Duration::from_millis(200)),
            _ => return false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_test_set_is_built_ahead_with_its_own_arguments() {
        // no spec clause: gate tooling (GATE-VARIANT-BUILD-OVERLAP). Built ahead with other features, the step
        // rebuilds (the gain is lost silently), so the prebuild's arguments are the step's plus `--no-run`.
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap_or(Path::new("."));
        let p = plan(root, "cargo");
        for r in crate::coverage::RUNS.iter().filter(|r| r.dir.is_empty()) {
            let what = format!("test set {}", r.id());
            let c = p.iter().find(|(w, _)| *w == what).and_then(|(_, c)| c.as_ref().ok()).unwrap_or_else(|| panic!("{what}: not planned"));
            let got: Vec<String> = c.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
            let mut want = vec!["test".to_string()];
            want.extend(r.args());
            want.extend(["--no-run".to_string(), "-j".to_string(), jobs()]);
            assert_eq!(got, want, "{what}");
        }
        // The interposed suite's runs with its features, native-examples' crate steps as the step runs them.
        let args = |w: &str| -> Vec<String> {
            let c = p.iter().find(|(x, _)| x == w).and_then(|(_, c)| c.as_ref().ok()).unwrap_or_else(|| panic!("{w}: not planned"));
            c.get_args().map(|a| a.to_string_lossy().into_owned()).collect()
        };
        let runs = crate::nextest::interposed_runs(root).expect("the interposed runs");
        assert!(!runs.is_empty());
        for sel in runs {
            let mut want: Vec<String> = ["test", "--no-run", "-j", &jobs()].map(String::from).to_vec();
            want.extend(sel.iter().cloned());
            want.extend(["--features".to_string(), crate::nextest::INTERPOSED_FEATURES.to_string()]);
            assert_eq!(args(&format!("interposed {}", sel.join(" "))), want);
        }
        for f in crate::native_examples::CRATE_FEATURES {
            for step in crate::native_examples::crate_steps(f) {
                let mut want: Vec<String> = vec![step[0].to_string(), "-j".to_string(), jobs()];
                want.extend(step[1..].iter().map(|s| s.to_string()));
                if step[0] == "test" {
                    want.push("--no-run".into());
                }
                assert_eq!(args(&format!("native-examples {} {f}", step[0])), want);
            }
        }
        // The release build of native-examples' step 6 as the step runs it (GATE-VARIANT-BUILD-OVERLAP-2): built ahead
        // in another profile or with other rustc arguments, the step rebuilds it (about a minute on a heavy train).
        let z = crate::native_examples::SECURE_ZERO_BUILD;
        let mut want: Vec<String> = vec![z[0].to_string(), "-j".to_string(), jobs()];
        want.extend(z[1..].iter().map(|s| s.to_string()));
        assert_eq!(args("native-examples secure_zero_codegen"), want);
    }

    #[test]
    fn a_test_set_that_fails_fails_its_step() {
        // no spec clause: gate tooling (GATE-VARIANT-BUILD-OVERLAP). The step runs its own command whatever was built
        // ahead: a variant that does not build fails the step, named.
        let r = crate::coverage::run_each(crate::coverage::RUNS, |_| Ok(Command::new("false")));
        let e = r.expect_err("every command failed");
        for run in crate::coverage::RUNS {
            assert!(e.contains(&run.id()), "{e}");
        }
        assert!(crate::coverage::run_each(crate::coverage::RUNS, |_| Ok(Command::new("true"))).is_ok());
    }

    #[test]
    fn the_tests_start_line_is_recognised_and_build_lines_are_not() {
        // no spec clause: gate tooling (GATE-VARIANT-BUILD-OVERLAP). Started during nextest's build, the prebuild
        // would wait on cargo's lock and delay the main run.
        assert!(crate::nextest::run_started("    Starting 7685 tests across 353 binaries (791 tests skipped)"));
        for l in ["   Compiling niji-boundary v0.1.0", "    Finished `test` profile [unoptimized] target(s) in 2m 05s", "        PASS [   0.458s] (   1/7685) niji::starting tests across"] {
            assert!(!crate::nextest::run_started(l), "{l}");
        }
    }
}
