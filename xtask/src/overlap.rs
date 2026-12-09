//! GATE-VARIANT-BUILD-OVERLAP: the train's later variant builds, run ahead beside the main nextest run.
//!
//! The steps after the main run (`test-sets`, the native pass's setup, the interposed suite, `native-examples`) each
//! build a variant the main run does not (other crate features, the prefixed interpreter). On a train whose change
//! touches the workspace crates they rebuild for minutes, one after another, while the main run's tail leaves most of
//! its test threads idle. [`Prebuild::start`] runs the same builds (`cargo test --no-run` with each step's own
//! arguments, the steps' `clippy`, the interpreter's cargo build) at nice 19 once nextest's build has ended (cargo's
//! lock on the target directory is free). It changes only when the artefacts exist: every later step still runs its
//! own command, so a variant that does not build fails its step, and one built ahead with other features is rebuilt
//! by its step (cargo freshness). Output goes to `target/niji-prebuild.log`; [`Prebuild::finish`] prints one line.
use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use std::os::unix::process::CommandExt;

/// The builds of the target directory's chain, in step order: `(what, command)`. Each is its step's own command with
/// `--no-run` added (`clippy` as the step runs it), so the step then finds the artefacts fresh.
pub fn plan(root: &Path, cargo: &str) -> Vec<(String, Result<Command, String>)> {
    let mut v = Vec::new();
    for r in crate::coverage::RUNS {
        v.push((format!("test set {}", r.id()), r.command(root, cargo).map(|mut c| {
            c.arg("--no-run");
            c
        })));
    }
    let feat = ["--features".to_string(), crate::nextest::INTERPOSED_FEATURES.to_string()];
    match crate::nextest::interposed_runs(root) {
        Ok(runs) => {
            for sel in runs {
                let mut c = Command::new(cargo);
                crate::nextest::poison(&mut c).current_dir(root).args(["test", "--no-run"]).args(&sel).args(&feat);
                v.push((format!("interposed {}", sel.join(" ")), Ok(c)));
            }
        }
        Err(e) => v.push(("interposed".into(), Err(e))),
    }
    for f in ["static", "dynamic"] {
        let mut c = Command::new(cargo);
        c.current_dir(root).args(["clippy", "-q", "-p", "niji-native", "--all-targets", "--features", f, "--", "-D", "warnings"]);
        v.push((format!("native-examples clippy {f}"), Ok(c)));
        let mut c = Command::new(cargo);
        c.current_dir(root).args(["test", "-q", "-p", "niji-native", "--lib", "--features", f, "--no-run"]);
        v.push((format!("native-examples test {f}"), Ok(c)));
    }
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
        if let Ok(k) = self.kids.lock() {
            for c in k.iter() {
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
    let ld = crate::pass2::root_dir(root).and_then(|p| crate::so::native_ld_cargo(root, &p)).ok().and_then(spawn);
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
            want.push("--no-run".into());
            assert_eq!(got, want, "{what}");
        }
    }

    #[test]
    fn a_test_set_that_fails_fails_its_step() {
        // no spec clause: gate tooling (GATE-VARIANT-BUILD-OVERLAP). The step runs its own command whatever was built
        // ahead: a variant that does not build fails the step, named.
        let runs: Vec<&crate::coverage::Run> = crate::coverage::RUNS.iter().filter(|r| r.dir.is_empty()).collect();
        let r = crate::coverage::run_each(crate::coverage::RUNS, |_| Ok(Command::new("false")));
        let e = r.expect_err("every command failed");
        for run in runs {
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
