//! Running a command in a copy: build tags, logged runs, process groups, failure catchers and the results file.

use super::*;

/// Whether `dir` lies on a RAM file system (tmpfs, or a zram device), from `/proc/mounts`.
pub(super) fn on_ram(dir: &Path) -> Option<bool> {
    let (dev, _, fstype) = mount_entry(dir)?;
    Some(fstype == "tmpfs" || fstype == "ramfs" || dev.starts_with("/dev/zram"))
}

/// The device, mount point and type of the longest mount point `dir` lies under.
fn mount_entry(dir: &Path) -> Option<(String, String, String)> {
    let mounts = fs::read_to_string("/proc/mounts").ok()?;
    mounts
        .lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            (f.len() >= 3).then(|| (f[0].to_string(), f[1].replace("\\040", " "), f[2].to_string()))
        })
        .filter(|(_, mnt, _)| dir.starts_with(mnt))
        .max_by_key(|(_, mnt, _)| mnt.len())
}

/// The one build tag of this plants run (PLANTS-BUILD-2): the baseline and every mutant copy build their products with
/// it (`so::build_tag`), so a mutant outside the crates that carry the tag does not rebuild them in every product
/// target directory. Constant for the run, and another for each run (the process id; a run's copy and target
/// directories are new). The products of a plants copy carry it instead of a hash of their sources: the ld.so
/// start-up check compares the two products of one build, which carry the same one.
pub(super) fn run_build_tag() -> String {
    format!("plants-{}", std::process::id())
}

/// PLANTS-WARM-COPY-2: the build tag of the warm copies, the same in every run and every copy. The tag is a cargo input
/// of the crates that carry it (`niji-boundary`, `niji-ld`) and of the loader-side builds (`ld.so`, `ldconfig`,
/// `localedef`), so a tag new in every run ([`run_build_tag`]) rebuilt them, and everything built on them, in every
/// warm copy's baseline whatever the tree held. With one fixed tag cargo's own freshness check decides, as it does for
/// every other crate of a warm copy and for every mutant of one run (which share one tag): a file the sync or a reset
/// wrote has a fresh mtime, so what was built from its old text rebuilds. Both products of one build still carry one
/// tag (the ld.so start-up check). PLANTS-ONE-BASELINE: one tag for every copy (it was one per copy), so the copies of
/// a run, synced to one tree by content, build the same baseline products and one copy's set serves the others
/// ([`Baselines`]). A cold copy keeps the run's tag (also one for every copy).
pub(super) fn warm_build_tag() -> String {
    "plants-warm".to_string()
}

/// Run `argv` (or `sh -c <cmd>`) in `cwd` under `timeout` seconds counted by [`clock`] (time spent waiting for a CPU
/// is not counted), its output into `log`, with `NIJI_LAYOUT_TRACE` set for `layout` (a product build, and a command
/// that builds the products itself, get the plant's layout) and the copy's build `tag` ([`run_build_tag`],
/// [`warm_build_tag`]), and the copy's incremental switch for a dev-profile command (`inc`, [`Incremental::env_for`]);
/// how it ended, or an error (not judged at the wall-clock backstop, or not run or ended).
pub(super) fn run_logged(cwd: &Path, argv: &[String], log: &Path, timeout: u64, layout: crate::hotlists::Layout, tag: &str, inc: Option<&Incremental>) -> Result<End, String> {
    let file = fs::File::create(log).map_err(|e| format!("cannot create {}: {e}", log.display()))?;
    let err = file.try_clone().map_err(|e| e.to_string())?;
    // The child leads its own process group, so one group signal reaches every grandchild, such as the gdb and probes
    // a build-time trace starts, however the step ended.
    let mut cmd = clock::command(argv);
    cmd.current_dir(cwd)
        // A target directory from the environment would build (and test) outside the copy.
        .env_remove("CARGO_TARGET_DIR")
        .env(crate::hotlists::TRACE_ENV, layout_env(layout))
        .env(crate::so::PLANTS_TAG_ENV, tag)
        .stdout(file)
        .stderr(err);
    cmd.envs(inc.map(|i| i.env_for(argv)).unwrap_or_default());
    let run = clock::run(cmd, std::time::Duration::from_secs(timeout), clock::Source::Cgroup).map_err(|e| format!("{argv:?}: {e}"))?;
    let end = run.judged().map_err(|e| format!("{argv:?}: {e}"))?;
    if end == End::Limit {
        println!("plants: {argv:?} ended at its {timeout} s limit after {:.0} s ({:.0} s lost waiting for a CPU, from {:?}, not counted)", run.wall, run.wall - run.counted, run.source);
    }
    Ok(end)
}

pub(super) fn sh(cmd: &str) -> Vec<String> {
    vec!["sh".into(), "-c".into(), cmd.into()]
}

pub(super) fn tail(log: &Path, n: usize) -> String {
    let text = fs::read_to_string(log).unwrap_or_default();
    let lines: Vec<&str> = text.lines().collect();
    lines[lines.len().saturating_sub(n)..].join("\n")
}

/// Whether the log matches the extended regular expression (`grep -E`).
pub(super) fn log_matches(log: &Path, re: &str) -> bool {
    Command::new("grep").args(["-q", "-E", "-e", re]).arg(log).stdin(Stdio::null()).status().is_ok_and(|s| s.success())
}

/// Whether `text` matches the extended regular expression, by the same `grep -E` as [`log_matches`].
pub(super) fn text_matches(text: &str, re: &str) -> bool {
    let Ok(mut child) = Command::new("grep").args(["-q", "-E", "-e", re]).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() else { return false };
    if let Some(mut stdin) = child.stdin.take() {
        // grep -q may exit at its first match and close the pipe: a write error then is not a failure.
        let _ = stdin.write_all(text.as_bytes());
    }
    child.wait().is_ok_and(|s| s.success())
}

/// The catcher text for a log whose build failed to compile.
pub(super) const BUILD_FAILED_CATCHER: &str = "the build (the mutant does not compile)";

/// Whether `log` reports a Rust or build-script compilation failure rather than a test failure.
pub fn is_compile_error(log: &str) -> bool {
    log.lines().any(|line| {
        let t = line.trim();
        t.starts_with("error: could not compile") || t.starts_with("error: failed to run custom build command for")
    })
}

/// XTASK-PLANTS-CATCHER: what caught a plant, read from its command's log: `<test binary> <test name>` of the
/// first failing test the log names, so a run's record says which test is the evidence for the plant.
///
/// It reads a `cargo test` log (`Running <src> (<path>/<target>-<hash>)` names the binary, `test <name> ... FAILED`
/// the test, `Doc-tests <crate>` the doctests) and a nextest one (`FAIL [ 0.1s] (1/9) <crate>::<target> <name>`, or
/// any other failing status). Without a failing test line: the first panic of a thread named after a test, then a
/// panic outside a named test (`thread 'main'`, `'<unnamed>'`) with the binary it happened in, then the binary
/// cargo asks to rerun, then a build that does not compile.
pub fn catcher(log: &str) -> String {
    let mut binary: Option<String> = None;
    let mut panic: Option<(Option<String>, String)> = None;
    let mut rerun: Option<String> = None;
    let mut compile = false;
    let named = |binary: &Option<String>, test: &str| match binary {
        Some(b) => format!("{b} {test}"),
        None => format!("{test} (the test binary is not named in the log)"),
    };
    for line in log.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("Running ") {
            // `Running \`target/debug/xtask ...\`` is cargo running a program, not a test binary.
            if !rest.starts_with('`') {
                let path = rest.rsplit_once('(').map_or(rest, |(_, p)| p.trim_end_matches(')'));
                let file = path.rsplit('/').next().unwrap_or(path);
                let target = file.rsplit_once('-').filter(|(_, h)| !h.is_empty() && h.bytes().all(|b| b.is_ascii_hexdigit())).map_or(file, |(s, _)| s);
                binary = Some(target.to_string());
            }
        } else if let Some(krate) = t.strip_prefix("Doc-tests ") {
            binary = Some(format!("doctests::{}", krate.trim()));
        } else if let Some(test) = t.strip_prefix("test ").and_then(|r| r.strip_suffix(" ... FAILED")) {
            return named(&binary, test);
        } else if let Some(id) = nextest_failure(t) {
            return id;
        } else if let Some((thread, after)) = t.strip_prefix("thread '").and_then(|r| r.split_once('\'')) {
            if panic.is_none() && after.contains("panicked at") {
                panic = Some((binary.clone(), thread.to_string()));
            }
        } else if let Some(args) = t.strip_prefix("error: test failed, to rerun pass `") {
            rerun = rerun.or_else(|| Some(args.split('`').next().unwrap_or("").to_string()));
        } else if t.starts_with("error: could not compile") || t.starts_with("error: failed to run custom build command for") {
            compile = true;
        }
    }
    let binary = binary.or_else(|| rerun.as_ref().map(|args| format!("`{args}`")));
    match panic {
        Some((b, thread)) if thread != "main" && thread != "<unnamed>" => named(&b, &thread),
        Some((b, thread)) => format!("{} (a panic outside a named test, thread '{thread}')", b.or(binary).unwrap_or_else(|| "a binary the log does not name".into())),
        None if compile && rerun.is_none() => BUILD_FAILED_CATCHER.into(),
        None => match binary {
            Some(b) => format!("{b} (the log names no failing test)"),
            None => super::skips::NOTHING_NAMED.into(),
        },
    }
}

/// A nextest line reporting a test that did not pass: `<STATUS> [ <secs>s] [(<n>/<m>)] <binary> <test>`.
pub(super) fn nextest_failure(t: &str) -> Option<String> {
    let (status, rest) = t.split_once(' ')?;
    if !crate::nextest::failing_status(status) {
        return None;
    }
    let (_, mut rest) = rest.trim_start().strip_prefix('[')?.split_once(']')?;
    rest = rest.trim_start();
    if rest.starts_with('(') {
        rest = rest.split_once(')')?.1.trim_start();
    }
    let id = rest.trim_end();
    (!id.is_empty()).then(|| id.to_string())
}

/// The first line of the results block `results.txt` appends to the plants file.
pub(super) const RESULTS_HEADER: &str = "# cargo xtask plants results";

/// The plants file with the run's results appended as comments (the parser skips them), replacing the block an
/// earlier run left in it.
pub(super) fn with_results(text: &str, summary: &str, results: &[String]) -> String {
    let kept = text.find(&format!("\n{RESULTS_HEADER}")).map_or(text, |i| &text[..=i]);
    let kept = if kept.starts_with(RESULTS_HEADER) { "" } else { kept };
    let mut out = kept.to_string();
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    out.push_str(&format!("{RESULTS_HEADER} ({summary}):\n"));
    for r in results {
        out.push_str(r);
        out.push('\n');
    }
    out
}

/// Write a file anew (a fresh mtime, so cargo rebuilds what depends on it).
pub(super) fn write_fresh(path: &Path, text: &str) -> Result<(), String> {
    fs::write(path, text).map_err(|e| format!("cannot write {}: {e}", path.display()))
}

pub(super) fn refused(msg: String) -> Outcome {
    eprintln!("plants: REFUSED: {msg}");
    Outcome { code: EXIT_REFUSED, verdicts: Vec::new() }
}
