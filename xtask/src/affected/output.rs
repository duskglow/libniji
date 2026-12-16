//! Git queries, the printed selection and the outcome of each step (failed tests, conformance tails, summary).

use super::*;

pub(super) fn git(root: &Path, args: &[&str]) -> Result<String, String> {
    let out = Command::new("git").current_dir(root).args(args).output().map_err(|e| format!("cannot run git: {e}"))?;
    if !out.status.success() {
        return Err(format!("git {}: {}", args.join(" "), String::from_utf8_lossy(&out.stderr).trim()));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// D-X.41: `git diff -U0` of `xtask/` (the working tree against the merge base with `base`, as `changed_files`).
/// `None` without git history or base (a VM tree: the caller keeps the sync's `.changed.xtask`, if any). An untracked
/// file is not in it, so it is never shown to be test-only.
pub(super) fn git_xtask_diff(root: &Path, base: &str) -> Option<String> {
    git_base_diff(root, base, "xtask/")
}

/// `git diff -U0` of directory `dir` (the working tree against the merge base with `base`); `None` without git
/// history or base. Shared by the xtask diff (D-X.41) and the entry tables' diff (AFFECTED-LAYOUT-ROWS).
pub(super) fn git_base_diff(root: &Path, base: &str, dir: &str) -> Option<String> {
    git(root, &["rev-parse", "--verify", "--quiet", "HEAD"]).ok()?;
    let base = if git(root, &["rev-parse", "--verify", "--quiet", base]).is_ok() { base } else if base == "origin/main" { "main" } else { return None };
    let mb = git(root, &["merge-base", "HEAD", base]).ok()?;
    git(root, &["diff", "-U0", "--no-color", "--no-ext-diff", mb.trim(), "--", dir]).ok()
}

/// Changed file names: the working tree against the merge base with `base`, plus untracked.
/// Without git history (a VM role tree has an empty repository), the `.changed` list the sync wrote.
pub(crate) fn changed_files(root: &Path, base: &str) -> Result<Vec<String>, String> {
    if git(root, &["rev-parse", "--verify", "--quiet", "HEAD"]).is_err() {
        let list = std::fs::read_to_string(root.join(".changed"))
            .map_err(|e| format!("no git history and no .changed list ({e}); sync with sync_tree.sh or pass --files"))?;
        let set: BTreeSet<String> = list.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect();
        return Ok(set.into_iter().collect());
    }
    let base = if git(root, &["rev-parse", "--verify", "--quiet", base]).is_ok() {
        base.to_string()
    } else if base == "origin/main" && git(root, &["rev-parse", "--verify", "--quiet", "main"]).is_ok() {
        "main".to_string()
    } else {
        return Err(format!("base `{base}` does not exist"));
    };
    let mb = git(root, &["merge-base", "HEAD", &base])?;
    let mut set = BTreeSet::new();
    for l in git(root, &["diff", "--name-only", mb.trim()])?.lines() {
        set.insert(l.trim().to_string());
    }
    for l in git(root, &["status", "--porcelain", "--untracked-files=all"])?.lines() {
        let Some(rest) = l.get(3..) else { continue };
        let name = rest.rsplit(" -> ").next().unwrap_or(rest).trim().trim_matches('\u{22}');
        set.insert(name.to_string());
    }
    set.retain(|s| !s.is_empty());
    Ok(set.into_iter().collect())
}

/// GATE-DEV-NO-FULL: the plan's lines for the escalations left to the train, where the FULL line was; the hand-back
/// quotes them (`precheck` and `handback-check` accept a gate log that carries them).
pub fn train_lines(sel: &Selection) -> Vec<String> {
    sel.train.iter().map(|r| format!("FULL: the train's ({r})")).collect()
}

pub(super) fn print_selection(repo: &Repo, files: &[String], sel: &Selection) {
    println!("changed files: {}", files.len());
    for f in files {
        println!("  {f}");
    }
    if !prechecks(sel).is_empty() {
        println!("prechecks (first, in seconds; a red one stops the run): {}", prechecks(sel).join(", "));
    }
    if !sel.full.is_empty() {
        println!("FULL (escalated; run the whole gate):");
        for r in &sel.full {
            println!("  {r}");
        }
        return;
    }
    for l in train_lines(sel) {
        println!("{l}");
    }
    for n in &sel.notes {
        println!("note: {n}");
    }
    if sel.only {
        println!("ONLY mode: the named binaries and nothing else. NOT A GATE (no stubs, policy checks or clippy).");
    } else {
        println!("checks: stubs (with trace), purity, unsafe-audit, csys-audit");
    }
    for (c, why) in &sel.clippy {
        println!("clippy: {c}  [{why}]");
    }
    if sel.xtask_tests {
        println!("test: xtask unit tests (cargo test -p xtask)");
    } else if sel.xtask_narrowed() {
        // XTASK-RECORD-READERS: the narrowed set, each with why it was chosen.
        for (f, why) in &sel.xtask_readers.units {
            println!("test: xtask unit tests matching `{f}`  [{why}]");
        }
        for (t, why) in &sel.xtask_readers.itests {
            println!("test: xtask --test {t}  [{why}]");
        }
    }
    for c in &sel.xtask_cmds {
        println!("xtask: cargo xtask {c}");
    }
    for (c, why) in &sel.libs {
        println!("lib: {c}  [{why}]");
    }
    for ((c, t), why) in &sel.tests {
        println!("test: {c}::{t}  [{why}]");
    }
    for (id, why) in &sel.test_sets {
        let args = crate::coverage::by_id(id).map(|r| r.args().join(" ")).unwrap_or_default();
        println!("test set: {id} (cargo test {args})  [{why}]");
    }
    for (n, why) in &sel.conf {
        println!("conformance: {n}  [{why}]");
    }
    for (s, why) in &sel.scripts {
        println!("script: bash {s}  [{why}]");
    }
    println!("selected: {} of {} test targets, {} of {} conformance programs, {} unit-test libs, {} of {} validation self-tests", sel.tests.len(), repo.targets.len(), sel.conf.len(), repo.conf.len(), sel.libs.len(), sel.scripts.len(), VALIDATION_SELF_TESTS.len());
}

/// How one step ended. `Skipped` is only for a test step that failed solely because no test matched.
#[derive(Debug, PartialEq, Clone, Copy)]
pub(super) enum Outcome {
    Ok,
    Skipped,
    Failed,
}

/// TS-2b (TOOL-CLEAN, 2026-10-08): was this failed test step a failure ONLY because no test matched the selection?
/// `step_out` is THAT step's own output (never the cumulative log). nextest (through `xtask nextest`) then prints
/// `error: no tests to run` and the wrapper ends with `xtask nextest: ... failed: exit status: 4`; anything else
/// that looks like a failure (a failed test, a build error, another exit status, an unknown `error` line) keeps it
/// FAILED. An empty test binary in a run that has tests, or "0 passed / 0 failed" alone, is NOT this.
pub(super) fn no_tests_only(step_out: &str) -> bool {
    let mut saw = false;
    for l in step_out.lines() {
        let t = l.trim();
        if t == "error: no tests to run" {
            saw = true;
        } else if t.starts_with("---- ") || t.starts_with("error") || t.contains("could not compile") {
            return false;
        } else if let Some(r) = t.strip_prefix("test result: ") {
            // The wrapper's own line for the empty run; a real failure has failed tests.
            if !r.contains("; 0 failed;") || !r.contains(" 0 passed;") {
                return false;
            }
        } else if t.starts_with("xtask ") && !t.ends_with("failed: exit status: 4") {
            return false;
        }
    }
    saw
}

pub(super) fn classify_step(success: bool, step_out: &str, allow_skip: bool) -> Outcome {
    if success {
        Outcome::Ok
    } else if allow_skip && no_tests_only(step_out) {
        Outcome::Skipped
    } else {
        Outcome::Failed
    }
}

/// HOT-TEXT-COUNTS-ON-PASS: the summary's near-edge lines, the distinct `WARN near the edge ...` lines of the steps'
/// log (the nextest summary's bounded counts under 1% headroom, the layout verdict's bins under 1% of a window), from
/// the `WARN` on, sorted; empty when there are none. A near edge is not a failure.
pub(super) fn near_edge_report(log: &str) -> String {
    let near: BTreeSet<&str> = log.lines().filter_map(|l| l.find("WARN near the edge").and_then(|i| l.get(i..))).collect();
    if near.is_empty() {
        return String::new();
    }
    let mut out = format!("WARN lines: {} (bounds near the edge: under 1% headroom; not a failure)\n", near.len());
    for l in near {
        out.push_str(&format!("  {l}\n"));
    }
    out
}

/// The number of skip lines a log holds ([`crate::skip_line`]): a raw line counts once, a line the nextest
/// report folded (`... (xN)`) counts N.
pub(super) fn count_skips(log: &str) -> u64 {
    log.lines().filter_map(crate::skip_line::parse).map(|s| s.n).sum()
}

/// A step's line, and for a failed test step the report of `failed_tests_report`, go to `out` (the console; a buffer in
/// the unit tests). `test_crate` is `Some(crate)` for a test step: it may be a skip (`no_tests_only`), and when it fails
/// its failing tests are named right under its FAIL line, before the next step starts (XTASK-AFFECTED-FAIL-EARLY).
pub(super) fn step_out(root: &Path, log: &Path, label: &str, cmd: &mut Command, test_crate: Option<&str>, out: &mut dyn std::io::Write) -> Outcome {
    use std::io::Write;
    let allow_skip = test_crate.is_some();
    let started = Instant::now();
    // This step's own output starts where the log ends now (the classification never reads earlier steps).
    let from = fs::metadata(log).map_or(0, |m| m.len());
    let file = fs::OpenOptions::new().create(true).append(true).open(log);
    let mut stopped = None;
    let (success, failed_to_start) = match file.and_then(|f| f.try_clone().map(|g| (f, g))) {
        Ok((out, err)) => {
            let _ = writeln!(&out, "== {label}");
            match super::memory::run_watched(label, cmd.current_dir(root).stdout(Stdio::from(out)).stderr(Stdio::from(err))) {
                Ok((status, peak, killed)) => {
                    use std::os::unix::process::ExitStatusExt;
                    stopped = super::memory::cap_stop(status.success(), status.signal(), killed, memory_room(), peak);
                    (status.success(), false)
                }
                Err(e) => {
                    eprintln!("cannot run step {label}: {e}");
                    (false, true)
                }
            }
        }
        Err(e) => {
            eprintln!("cannot open {}: {e}", log.display());
            (false, true)
        }
    };
    if stopped.is_some() {
        // Stopped by this run's memory cap or a signal: what it was building is distrusted by the next run.
        super::memory::mark_stopped(root, label);
    }
    let own = if failed_to_start || success || !allow_skip {
        String::new()
    } else {
        let bytes = fs::read(log).unwrap_or_default();
        String::from_utf8_lossy(&bytes[(from as usize).min(bytes.len())..]).into_owned()
    };
    let outcome = if stopped.is_some() { Outcome::Failed } else { classify_step(success, &own, allow_skip) };
    if outcome == Outcome::Skipped {
        // Relabel this step's slice of the log so no later reader (summary, ~/bin/test-summary) counts a failed suite.
        let bytes = fs::read(log).unwrap_or_default();
        let cut = (from as usize).min(bytes.len());
        let relabelled = own.replace("error: no tests to run", "skipped: no tests to run").replace("test result: FAILED.", "no tests ran, so not a suite result:").replace("xtask nextest:", "xtask nextest (skipped):");
        let _ = fs::write(log, [&bytes[..cut], relabelled.as_bytes()].concat());
    }
    let shown = match outcome {
        Outcome::Ok => "ok  ",
        Outcome::Skipped => "skip",
        Outcome::Failed => "FAIL",
    };
    if outcome == Outcome::Failed {
        log_step_failed(log, label, stopped.as_deref().unwrap_or(""));
    }
    // A stop's FAIL line says it is tooling (the cap, the peak); the failing tests below it are still named, since a
    // kill need not be the step's only failure.
    let note = match (&stopped, outcome) {
        (Some(why), _) => format!(": {why}"),
        (None, Outcome::Skipped) => "  (no test matched the selection: skipped, not failed)".to_string(),
        _ => String::new(),
    };
    let _ = writeln!(out, "{:>6.1}s  {shown}  {label}{note}", started.elapsed().as_secs_f64());
    if let (Outcome::Failed, Some(c)) = (outcome, test_crate) {
        let bytes = fs::read(log).unwrap_or_default();
        let first_line = bytes[..(from as usize).min(bytes.len())].iter().filter(|&&b| b == b'\n').count() + 1;
        let _ = write!(out, "{}", failed_tests_report(&own, c, log, first_line));
    }
    let _ = out.flush();
    outcome
}

/// How many failing tests a failed test step names under its FAIL line, and how many lines of each one's panic it
/// shows (XTASK-AFFECTED-FAIL-EARLY); a longer line is cut to `EARLY_WIDTH` characters.
pub(super) const EARLY_TESTS: usize = 10;
pub(super) const EARLY_PANIC_LINES: usize = 5;
pub(super) const EARLY_WIDTH: usize = 300;

/// The failing tests of a test step's own output, in order, each `<crate>[::<binary>] <test>` with the first lines of
/// its panic (empty when the output holds none). Two runners write it:
/// - nextest (through `xtask nextest`): a `<STATUS> [ 0.1s] (n/m) <binary id> <test>` line per test, a failing test's
///   captured output under header lines naming it, and at the end one `---- <binary id> <test> stdout ----` line per
///   failure (`nextest.rs`);
/// - `cargo test`: `Running <file> (<deps path>)` per binary, then `---- <test> stdout ----` followed by that test's
///   output for each failure; the name gets the binary of the `Running` line before it.
pub(super) fn failed_tests(own: &str, krate: &str) -> Vec<(String, Vec<String>)> {
    let lines: Vec<&str> = own.lines().collect();
    let mut binary = krate.to_string();
    // (full name, the name as its `---- ` line has it)
    let mut names: Vec<(String, String)> = Vec::new();
    for l in &lines {
        let t = l.trim();
        if let Some(r) = t.strip_prefix("Running ") {
            // "Running unittests src/lib.rs (target/debug/deps/niji_mem-0123)", "Running tests/x.rs (.../x-0123)"
            let deps = r.rsplit_once('(').map_or("", |(_, p)| p.trim_end_matches(')'));
            let stem = deps.rsplit('/').next().unwrap_or("");
            let stem = stem.rsplit_once('-').map_or(stem, |(s, _)| s);
            binary = if r.starts_with("unittests src/lib.rs") || stem.is_empty() { krate.to_string() } else if r.starts_with("unittests ") { format!("{krate}::bin/{stem}") } else { format!("{krate}::{stem}") };
        } else if let Some(n) = t.strip_prefix("---- ").and_then(|x| x.strip_suffix(" stdout ----")) {
            let full = if n.contains(' ') { n.to_string() } else { format!("{binary} {n}") };
            if !names.iter().any(|(f, _)| *f == full) {
                names.push((full, n.to_string()));
            }
        }
    }
    let mut panics: Vec<Vec<String>> = vec![Vec::new(); names.len()];
    // The failure whose output the scan is in: set by a line naming it (a nextest status or output header, a
    // `---- ` line), cleared by a line naming another test or ending a `cargo test` section.
    let mut current: Option<usize> = None;
    let mut i = 0;
    while i < lines.len() {
        let t = lines[i].trim();
        let section = t.strip_prefix("---- ").and_then(|x| x.strip_suffix(" stdout ----"));
        let named = names.iter().position(|(full, short)| section == Some(short.as_str()) || t.ends_with(full.as_str()) || t.contains(&format!("{full} ")));
        let status = t.split_once(" [").is_some_and(|(s, _)| !s.is_empty() && s.bytes().all(|b| b.is_ascii_uppercase() || b == b'-'));
        if named.is_some() {
            current = named;
        } else if status || t.starts_with("---- ") || lines[i] == "failures:" || lines[i].starts_with("test result: ") || t.starts_with("Running ") {
            // nextest indents a test's captured output (its own `failures:` and `test result:` lines too), under
            // `stdout ───` / `stderr ───` headers that do not name the test: only column-0 lines end a section.
            current = None;
        } else if let Some(k) = current.filter(|&k| panics[k].is_empty() && t.contains("panicked at")) {
            let indent = &lines[i][..lines[i].len() - lines[i].trim_start().len()];
            let mut j = i;
            while j < lines.len() && panics[k].len() < EARLY_PANIC_LINES {
                let p = lines[j].trim_end();
                let p = p.strip_prefix(indent).unwrap_or(p);
                let q = p.trim_start();
                if j > i && (q.is_empty() || q.starts_with("note: run with") || q.starts_with("stack backtrace:") || q.starts_with("---- ")) {
                    break;
                }
                let cut: String = p.chars().take(EARLY_WIDTH).collect();
                panics[k].push(if cut.len() < p.len() { format!("{cut} [line cut]") } else { cut });
                j += 1;
            }
            i = j;
            continue;
        }
        i += 1;
    }
    names.into_iter().map(|(f, _)| f).zip(panics).collect()
}

/// What a failed test step prints under its FAIL line: its failing tests (at most `EARLY_TESTS`, with the count of the
/// rest), the first `EARLY_PANIC_LINES` lines of each one's panic, and the log holding the step's whole output with
/// the line the step starts at. The end-of-run summary still lists every failure.
pub(super) fn failed_tests_report(own: &str, krate: &str, log: &Path, first_line: usize) -> String {
    let fails = failed_tests(own, krate);
    let mut out = String::new();
    if fails.is_empty() {
        out.push_str("        no failing test named in the step's output (a build error, or a runner that did not finish)\n");
        for e in own.lines().filter(|l| l.starts_with("error")).take(EARLY_PANIC_LINES) {
            out.push_str(&format!("          {}\n", e.chars().take(EARLY_WIDTH).collect::<String>()));
        }
    } else {
        out.push_str(&format!("        failing tests ({}):\n", fails.len()));
        for (name, panic) in fails.iter().take(EARLY_TESTS) {
            out.push_str(&format!("          {name}\n"));
            if panic.is_empty() {
                out.push_str("            (no panic message in the output; see the log)\n");
            }
            for p in panic {
                out.push_str(&format!("            | {p}\n"));
            }
        }
        if fails.len() > EARLY_TESTS {
            out.push_str(&format!("          ... and {} more failing tests (all are in the summary at the end)\n", fails.len() - EARLY_TESTS));
        }
    }
    out.push_str(&format!("        full output: {} (this step from line {first_line})\n", log.display()));
    out
}

/// TOOLS-9: a line `STEP FAILED: <label>: <why>` in the affected log, which `~/bin/test-summary` lists next to the
/// failing tests, so a failed step that is not a test (K5, a policy check, clippy, products) is never lost.
pub(super) fn log_step_failed(log: &Path, label: &str, why: &str) {
    use std::io::Write;
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(log) {
        let _ = writeln!(f, "STEP FAILED: {label}{}{}", if why.is_empty() { "" } else { ": " }, why.lines().next().unwrap_or(""));
    }
}

/// An in-process check (not a child command): its outcome is printed, and a failure is also written to the log.
pub(super) fn check_logged(log: &Path, label: &str, r: Result<(), String>) -> Result<(), ()> {
    match r {
        Ok(()) => {
            println!("  ok    {label}");
            Ok(())
        }
        Err(e) => {
            println!("  FAIL  {label}: {e}");
            log_step_failed(log, label, &e);
            Err(())
        }
    }
}

pub(super) fn step(root: &Path, log: &Path, label: &str, cmd: &mut Command) -> bool {
    step_out(root, log, label, cmd, None, &mut std::io::stdout()) == Outcome::Ok
}

/// TOOLS-7 (1): like `step`, and the step's own output (everything it appended to `log`) is also written to
/// `<root>/target/<name>`, so a failed step's FULL output (clippy: every error with its context, not only the
/// first error line of the summary) survives in one file. The file is removed first, so it is never a stale one.
pub(super) fn step_saving(root: &Path, log: &Path, label: &str, cmd: &mut Command, name: &str) -> bool {
    let dest = root.join("target").join(name);
    let _ = fs::remove_file(&dest);
    let from = fs::metadata(log).map_or(0, |m| m.len());
    let ok = step(root, log, label, cmd);
    let bytes = fs::read(log).unwrap_or_default();
    let _ = fs::write(&dest, &bytes[(from as usize).min(bytes.len())..]);
    if !ok {
        println!("        full output of the failed step: {}", dest.display());
    }
    ok
}

/// How many trailing lines of a failed conformance program's stdout, and of its stderr, `affected` prints (D-X.27).
pub(super) const CONF_TAIL_LINES: usize = 40;
/// A longer line of that output is cut to this many characters (one runaway line does not flood the console).
pub(super) const CONF_TAIL_WIDTH: usize = 300;

/// D-X.27: the selected conformance programs as one step (`conformance/run.sh <name>...`): whether it passed, and when
/// it failed the report of `conformance_failures` (empty when it passed), which the caller prints to the console, where `cargo xtask plants` matches a plant's `msg:` (before, the console
/// named the step only, and a plant caught for the right reason by a program's own check was WARN-NO-MSG).
/// The run makes it a step after the products build (`conformance_step`) and reports a failure with
/// `conformance_report`; this runs the two alone.
#[cfg(test)]
pub(super) fn run_conformance(root: &Path, log: &Path, names: &[&str]) -> (bool, String) {
    let mut s = conformance_step(names);
    if run_one(root, log, &mut s, &mut std::io::stdout()) == Outcome::Ok {
        return (true, String::new());
    }
    (false, conformance_report(root, &read(log), &s.label))
}

/// The selected conformance programs `names` as one step (`conformance/run.sh <name>...`).
pub(super) fn conformance_step<'a>(names: &[&str]) -> RunStep<'a> {
    let mut cmd = Command::new("sh");
    cmd.arg("conformance/run.sh").args(names);
    let mut s = RunStep::new(&format!("conformance ({} programs)", names.len()), cmd, None, false);
    s.products = ProductsUse::Reads;
    s
}

/// The report of a failed conformance step labelled `label`, from the run's log text `log` (`conformance_failures`
/// of that step's own text).
pub(super) fn conformance_report(root: &Path, log: &str, label: &str) -> String {
    conformance_failures(&root.join("conformance").join("build"), &step_text(log, label))
}

/// Linux x86-64 signal numbers (kernel UAPI `asm/signal.h`), for a status of 128 + n.
pub(super) fn signal_name(n: u32) -> Option<&'static str> {
    const NAMES: [&str; 31] = [
        "SIGHUP", "SIGINT", "SIGQUIT", "SIGILL", "SIGTRAP", "SIGABRT", "SIGBUS", "SIGFPE", "SIGKILL", "SIGUSR1", "SIGSEGV", "SIGUSR2", "SIGPIPE", "SIGALRM", "SIGTERM", "SIGSTKFLT", "SIGCHLD", "SIGCONT", "SIGSTOP", "SIGTSTP", "SIGTTIN", "SIGTTOU", "SIGURG", "SIGXCPU", "SIGXFSZ", "SIGVTALRM", "SIGPROF", "SIGWINCH", "SIGIO", "SIGPWR", "SIGSYS",
    ];
    NAMES.get((n as usize).wrapping_sub(1)).copied()
}

/// `status N, expected ...` of `run.sh`, with a status above 128 read as the shell does: death by signal N - 128.
pub(super) fn describe_status(detail: &str) -> String {
    let Some(rest) = detail.strip_prefix("status ") else { return detail.to_string() };
    let (n, tail) = rest.split_at(rest.find(',').unwrap_or(rest.len()));
    match n.trim().parse::<u32>() {
        Ok(rc) if rc > 128 && rc <= 128 + 64 => {
            let sig = rc - 128;
            format!("killed by signal {sig}{} (status {rc}){tail}", signal_name(sig).map(|s| format!(" {s}")).unwrap_or_default())
        }
        Ok(rc) => format!("exit status {rc}{tail}"),
        Err(_) => detail.to_string(),
    }
}

/// The last `CONF_TAIL_LINES` lines of `path` under a heading, each line prefixed `    | `, with a note when the file
/// had more lines (or a line was cut); `(empty)` or `(absent)` otherwise.
pub(super) fn conf_tail(what: &str, path: &Path) -> String {
    let Ok(bytes) = fs::read(path) else { return format!("  {what}: (absent: {})\n", path.display()) };
    let text = String::from_utf8_lossy(&bytes);
    let lines: Vec<&str> = text.lines().collect();
    if lines.is_empty() {
        return format!("  {what}: (empty)\n");
    }
    let skip = lines.len().saturating_sub(CONF_TAIL_LINES);
    let mut out = if skip > 0 {
        format!("  {what}: last {CONF_TAIL_LINES} of {} lines ({skip} cut; whole file {}):\n", lines.len(), path.display())
    } else {
        format!("  {what} ({} lines):\n", lines.len())
    };
    for l in &lines[skip..] {
        let n = l.chars().count();
        if n > CONF_TAIL_WIDTH {
            out.push_str(&format!("    | {} ... ({} more characters cut)\n", l.chars().take(CONF_TAIL_WIDTH).collect::<String>(), n - CONF_TAIL_WIDTH));
        } else {
            out.push_str(&format!("    | {l}\n"));
        }
    }
    out
}

/// D-X.27: for each program the step's own output (`own`, what `run.sh` printed) names as failed - a line
/// `conformance: FAIL <name> (<why>)` - its name, how it ended (the `conformance: <name>: ...` lines: exit status or
/// signal, missing stderr text) and the tails of its stdout and stderr in `build`. A program that did not build (or
/// whose helper did not) shows its build log instead: its stdout and stderr files there are an earlier run's. Programs
/// that passed print nothing; a failed step that names no program shows the end of its own output.
/// A dynamic-link program (CONF-DYN-HELPERS) runs twice: its lines name the run, `<name> (reference): ...` or
/// `<name> (libniji): ...`, and its FAIL line `FAIL <name> on libniji (stderr: conformance/build/<file>)` names the
/// run's own stderr file; the report prefixes each end with its run and tails that run's files.
pub(super) fn conformance_failures(build: &Path, own: &str) -> String {
    let mut failed: Vec<(&str, &str)> = Vec::new();
    let mut details: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for l in own.lines() {
        let Some(r) = l.strip_prefix("conformance: ") else { continue };
        if let Some(f) = r.strip_prefix("FAIL ") {
            let (name, why) = f.split_once(' ').unwrap_or((f, ""));
            let why = why.trim();
            let why = why.strip_prefix('(').map_or(why, |w| w.strip_suffix(')').unwrap_or(w));
            failed.push((name, why));
        } else if let Some((name, d)) = r.split_once(": ") {
            let (name, d) = match name.split_once(" (").and_then(|(n, run)| Some((n, run.strip_suffix(')')?))) {
                Some((n, run @ ("reference" | "libniji"))) => (n, format!("{run}: {}", describe_status(d))),
                _ => (name, describe_status(d)),
            };
            if !name.is_empty() && !name.contains(' ') {
                details.entry(name).or_default().push(d);
            }
        }
    }
    let mut out = String::new();
    if failed.is_empty() {
        let lines: Vec<&str> = own.lines().collect();
        out.push_str("conformance: the step failed but named no failed program; the end of its output:\n");
        for l in &lines[lines.len().saturating_sub(CONF_TAIL_LINES)..] {
            out.push_str(&format!("    | {l}\n"));
        }
        return out;
    }
    for (name, why) in failed {
        let how: Vec<String> = details.get(name).into_iter().flatten().cloned().collect();
        out.push_str(&format!("conformance FAILED: {name}: {}\n", if how.is_empty() { why.to_string() } else { how.join("; ") }));
        // The run's stderr file, as run.sh names it in the FAIL line (`<name>.log.stderr`, `<name>.log.<run>.stderr` for
        // one run of a dynamic-link program, `<name>.lh.log...` under --niji-headers); its stdout sits beside it.
        let in_build = |key: &str| {
            why.split_once(key).map(|(_, f)| f.split(')').next().unwrap_or(f)).filter(|f| !f.is_empty() && !f.contains('/'))
        };
        // A build failure's log, as the FAIL line names it (`see conformance/build/<name>[.lh].log`); a line naming
        // none (older formats, helper failures) falls back to `<name>.log`.
        let build_log = in_build("see conformance/build/").map_or_else(|| format!("{name}.log"), str::to_string);
        if let Some(file) = in_build("stderr: conformance/build/").and_then(|f| f.strip_suffix(".stderr")).filter(|f| !f.is_empty()) {
            out.push_str(&conf_tail("stdout", &build.join(format!("{file}.stdout"))));
            out.push_str(&conf_tail("stderr", &build.join(format!("{file}.stderr"))));
        } else if build.join(&build_log).exists() && (why.contains("does not build") || why.contains("helper")) {
            out.push_str(&conf_tail("build log", &build.join(&build_log)));
        }
    }
    out
}

/// A few lines from a cargo/xtask log, in the format of `~/bin/test-summary`.
pub(super) fn summary(log: &str) -> String {
    let (mut suites, mut ok, mut bad, mut skipped, mut passed, mut failed, mut ignored) = (0, 0, 0, 0, 0u64, 0u64, 0u64);
    let mut fails = BTreeSet::new();
    let mut errs: Vec<String> = Vec::new();
    // The "  --> file:line:col" after a kept error goes on that error's line (one per error).
    let mut want_loc = false;
    let mut seen = BTreeSet::new();
    let mut conf = String::new();
    for l in log.lines() {
        if want_loc {
            if let Some(loc) = l.trim_start().strip_prefix("--> ") {
                if let Some(e) = errs.last_mut() {
                    e.push_str(&format!(" [{}]", loc.trim()));
                }
                want_loc = false;
                continue;
            }
            if l.starts_with("error") || l.starts_with("test result: ") {
                want_loc = false;
            }
        }
        if let Some(r) = l.strip_prefix("test result: ") {
            suites += 1;
            if r.starts_with("ok.") {
                ok += 1;
            } else {
                bad += 1;
            }
            let w: Vec<&str> = r.split([' ', ';', '.']).filter(|s| !s.is_empty()).collect();
            for i in 1..w.len() {
                let n: u64 = w[i - 1].parse().unwrap_or(0);
                match w[i] {
                    "passed" => passed += n,
                    "failed" => failed += n,
                    "ignored" => ignored += n,
                    _ => {}
                }
            }
        } else if l == "skipped: no tests to run" {
            skipped += 1;
        } else if let Some(t) = l.strip_prefix("---- ").and_then(|x| x.strip_suffix(" stdout ----")) {
            fails.insert(t.to_string());
        } else if l.starts_with("error") && seen.insert(l.to_string()) {
            errs.push(l.to_string());
            want_loc = true;
        } else if l.starts_with("conformance: ") && l.contains("passed") {
            conf = l.to_string();
        }
    }
    let mut out = format!("suites: {suites} ({ok} ok, {bad} failed{}); tests: {passed} passed, {failed} failed, {ignored} ignored\n", if skipped > 0 { format!(", {skipped} skipped") } else { String::new() });
    if !conf.is_empty() {
        out.push_str(&conf);
        out.push('\n');
    }
    for t in fails.iter().take(15) {
        out.push_str(&format!("FAILED: {t}\n"));
    }
    if fails.len() > 15 {
        out.push_str(&format!("... {} more failed tests\n", fails.len() - 15));
    }
    for e in errs.iter().take(5) {
        out.push_str(e);
        out.push('\n');
    }
    out
}
