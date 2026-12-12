//! `cargo xtask bench`: run the benchmark examples in release mode and check the budgets in
//! `bench/budgets.tsv` (rule P6). A phase cannot exit with a budget regression. Benchmarks with
//! `ratio_host` rows also run once built against the host C library, and those rows are checked
//! against its times from the same run.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::process::Command;

mod build;
mod stress;
mod rows;
mod compare;
mod counts;
mod limits;
#[cfg(test)]
mod tests;

pub(crate) use self::build::*;
pub(crate) use self::stress::*;
pub(crate) use self::rows::*;
pub(crate) use self::compare::*;
pub(crate) use self::counts::*;
use self::limits::*;

/// How `run` uses the build: `Normal` builds then measures (the merge bench, unchanged);
/// `BuildOnly` builds everything the measuring run needs and stops (run it under the shared queue,
/// outside the exclusive timing lock); `NoBuild` measures only and FAILS if a program is missing or
/// older than its inputs (run it under the timing lock).
#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Normal,
    BuildOnly,
    NoBuild,
}

static NO_BUILD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// XTASK-BENCH-STAGE: this `--no-build` run measures a staged tree whose products matched `bench-stage.manifest`
/// by hash, so the mtime checks (`require_fresh`, `host_build_cached`) only require the programs to exist.
static STAGED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Tests that call `run`/`compare` hold this: the run state above is process-wide and tests run in parallel.
#[cfg(test)]
pub(crate) static RUN_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn mtime(p: &Path) -> Option<std::time::SystemTime> {
    fs::metadata(p).and_then(|m| m.modified()).ok()
}

/// The newest modification time of the files with these extensions below `dir`. `tests/` directories are skipped:
/// integration tests are never inputs of the library or of a bench program, and counting them made `--no-build`
/// refuse fresh products after a test-only change (2026-10-08: the baselines of e20ade9 and ccfca68 failed so: cargo
/// rightly kept `bench_kernel`, the check saw a newer test file).
fn newest_below(dir: &Path, exts: &[&str]) -> Option<std::time::SystemTime> {
    let mut best = None;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                if p.file_name().is_some_and(|n| n != "target" && n != ".git" && n != "tests") {
                    stack.push(p);
                }
            } else if p.extension().and_then(|x| x.to_str()).is_some_and(|x| exts.contains(&x)) {
                best = best.max(mtime(&p));
            }
        }
    }
    best
}

/// `--no-build` check: `exe` exists and is not older than `newest` (the newest of its inputs).
fn require_fresh(exe: &Path, newest: Option<std::time::SystemTime>, what: &str) -> Result<(), String> {
    match (mtime(exe), newest) {
        (Some(e), Some(n)) if e >= n => Ok(()),
        // a staged tree: the products were checked against the manifest by hash (`benchstage::load_verified`)
        (Some(_), _) if STAGED.load(std::sync::atomic::Ordering::Relaxed) => Ok(()),
        (None, _) => Err(format!("bench --no-build: {} is missing ({what}); run `cargo xtask bench --build-only` first", exe.display())),
        _ => Err(format!("bench --no-build: {} is older than its inputs ({what}); run `cargo xtask bench --build-only` again", exe.display())),
    }
}

/// BENCH_YIELD_CMD hook: runs the command (`sh -c`) and returns whether it yielded the machine (exit status 10).
/// `None`/empty (the variable unset) is a no-op; any other exit status, or a failure to start, is "did not yield"
/// (reported, never fatal: the bench goes on).
fn yield_point(cmd: Option<&str>) -> bool {
    let Some(cmd) = cmd.filter(|c| !c.trim().is_empty()) else { return false };
    match Command::new("sh").args(["-c", cmd]).status() {
        Ok(st) => match st.code() {
            Some(10) => true,
            Some(0) => false,
            other => {
                eprintln!("bench: BENCH_YIELD_CMD exited with {other:?}: not treated as a yield");
                false
            }
        },
        Err(e) => {
            eprintln!("bench: BENCH_YIELD_CMD could not run: {e}");
            false
        }
    }
}

/// Seconds of idle before the first measured round (thermal / frequency / cache settle after
/// another task's build): `BENCH_SETTLE_SECS`, default 12.
fn settle_secs(var: Option<&str>) -> u64 {
    var.and_then(|v| v.trim().parse().ok()).unwrap_or(12)
}

/// The whole environment of a C benchmark (BENCH-FIXED-ENV): fixed names, values and therefore lengths, on
/// both sides. `PATH` is for the rows that spawn `/bin/true` or search for a command, `HOME` for the
/// wordexp tilde rows; the harness adds `CBENCH_ROWS` / `CBENCH_COUNTERS` after this list. No `LANG`,
/// `LC_*`, `LANGUAGE` or `TZ`: the rows that need them set them themselves.
const BENCH_ENV: [(&str, &str); 2] = [("PATH", "/usr/local/bin:/usr/bin:/bin"), ("HOME", "/home/cbench")];

/// The command running a C benchmark: the name-service lookups run with a private /dev/shm
/// (see `private_shm`).
pub(crate) fn c_command(name: &str, exe: &Path) -> Command {
    stress_command(name, exe, STRESS.get().map_or(&[][..], Vec::as_slice), TUNABLES.get().map(String::as_str))
}

/// `cargo xtask bench [--runs N]`. Benchmarks with `ratio_host` rows run N rounds (default 5)
/// after a discarded warm-up round, the libniji and host-library builds alternating; the gate
/// statistic of such a row is the median libniji/glibc ratio over the rounds, checked against the
/// limit for this machine's CPU model in `bench/host_limits.tsv` (a CPU without entries is
/// measured and reported, not gated). The `bound` of a `ratio_host` row in `budgets.tsv` is the
/// target, which is reported but never fails the run.
///
/// Adaptive rounds (BENCH-TP): without `--runs` and without `BENCH_ROUNDS_FIXED=1` a benchmark
/// first runs `ROUNDS_FIRST` rounds; only if one of its rows is unsettled (`row_settled`) does it
/// run up to the full 5. `--runs N` or `BENCH_ROUNDS_FIXED=1` runs exactly N rounds as before.
/// Every round's values are written to `target/niji/bench/rounds.tsv` for replaying the rule.
pub fn run(root: &Path, args: &[String]) -> Result<(), String> {
    let mut runs = 5usize;
    let mut fixed = std::env::var("BENCH_ROUNDS_FIXED").is_ok_and(|v| !v.is_empty() && v != "0");
    let mut only: Option<Vec<String>> = None;
    let mut rows_sel: Option<std::collections::BTreeSet<(String, String)>> = None;
    let mut affected: Option<String> = None;
    let mut ab_from: Option<std::path::PathBuf> = None;
    let mut mode = Mode::Normal;
    let mut stage_out: Option<std::path::PathBuf> = None;
    let mut staged_flag = false;
    let mut base_ref: Option<String> = None;
    let mut tunables_opt: Option<String> = None;
    let (mut counters, mut counters_only, mut niji_only) = (false, false, false);
    let mut time_only: Option<Vec<String>> = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--counters" => counters = true,
            "--counters-only" => {
                counters = true;
                counters_only = true;
            }
            // CI-INSTR-COUNTED-PATH: the counted-only path plus timing rounds for these benches alone.
            "--time-only" => {
                let list: Vec<String> = it.next().filter(|v| !v.starts_with('-')).ok_or("--time-only needs a comma list of bench names (the benches that get timing rounds)")?.split(',').filter(|n| !n.is_empty()).map(str::to_string).collect();
                if list.is_empty() {
                    return Err("--time-only needs at least one bench name (`--counters-only` alone times none)".into());
                }
                time_only = Some(list);
                counters = true;
                counters_only = true;
            }
            "--niji-only" => niji_only = true,
            "--count-runs" => {
                let n: usize = it.next().and_then(|v| v.parse().ok()).filter(|&n| n >= 2).ok_or("--count-runs needs a number of counted runs, 2 or more")?;
                COUNT_RUNS.store(n, std::sync::atomic::Ordering::Relaxed);
            }
            "--runs" => {
                runs = it.next().and_then(|v| v.parse().ok()).filter(|&n| n > 0).ok_or("--runs needs a positive number")?;
                fixed = true;
            }
            "--ab-from" => ab_from = Some(std::path::PathBuf::from(it.next().ok_or("--ab-from needs the other tree (A; this tree is B)")?)),
            "--build-only" => mode = Mode::BuildOnly,
            "--no-build" => mode = Mode::NoBuild,
            "--stage" => {
                stage_out = Some(crate::benchstage::out_path(it.next().ok_or("--stage needs the tarball to write (for example stage.tar)")?));
                mode = Mode::BuildOnly;
            }
            "--base" => base_ref = Some(it.next().filter(|v| !v.starts_with('-')).ok_or("--base needs a git ref (for example origin/next)")?.clone()),
            "--staged" => {
                staged_flag = true;
                mode = Mode::NoBuild;
            }
            "--only" => only = Some(it.next().ok_or("--only needs a comma list of bench names")?.split(',').filter(|n| !n.is_empty()).map(str::to_string).collect()),
            "--rows" => {
                let list = it.next().ok_or("--rows needs a comma list of <bench>/<row>")?;
                let mut set = std::collections::BTreeSet::new();
                for x in list.split(',').filter(|x| !x.is_empty()) {
                    let (b, r) = x.split_once('/').ok_or(format!("--rows: `{x}` is not <bench>/<row>"))?;
                    set.insert((b.to_string(), r.to_string()));
                }
                rows_sel = Some(set);
            }
            "--rows-file" => {
                let f = it.next().ok_or("--rows-file needs a file (`cargo xtask bench-rows --out`)")?;
                let text = fs::read_to_string(f).map_err(|e| format!("{f}: {e}"))?;
                rows_sel = crate::benchrows::parse_rows_file(&text);
                if rows_sel.is_none() {
                    println!("bench: {f} selects every row (FULL)");
                }
            }
            "--stress" => {
                // STRESS-ENV-AUDIT: advisory, never gating (see `stress_command`).
                let list: Vec<String> = it.next().ok_or("--stress needs a comma list of profiles (env,path,fds,names,locale,deep,threads or all)")?.split(',').filter(|p| !p.is_empty()).map(str::to_string).collect();
                let list = if list.iter().any(|p| p == "all") { STRESS_PROFILES.iter().map(|p| p.to_string()).collect() } else { list };
                if let Some(bad) = list.iter().find(|p| !STRESS_PROFILES.contains(&p.as_str())) {
                    return Err(format!("--stress: unknown profile `{bad}` (known: {}, all)", STRESS_PROFILES.join(",")));
                }
                println!("bench: stress profiles {} (advisory: limits are set for the fixed environment)", list.join(","));
                let dir = root.join(STRESS_DIR);
                prepare_stress(&dir, &list)?;
                let _ = STRESS_AT.set(fs::canonicalize(&dir).unwrap_or(dir));
                let _ = STRESS.set(list);
            }
            "--affected" => affected = Some(it.next().ok_or("--affected needs a base ref (ignored in a tree without git: the .changed list)")?.clone()),
            "--tunables" => {
                let v = it.next().ok_or("--tunables needs a GLIBC_TUNABLES value (for example glibc.cpu.hwcaps=-AVX2)")?;
                tunables_opt = Some(v.clone());
            }
            other => return Err(format!("bench: unknown argument `{other}`")),
        }
    }
    set_tunables(tunables_opt)?;
    if base_ref.is_some() && stage_out.is_none() {
        return Err("bench: --base <ref> stages a second tree and needs --stage <out.tar>".into());
    }
    if stage_out.is_some() && mode != Mode::BuildOnly {
        return Err("bench: --stage builds and stages; it does not combine with --no-build/--staged".into());
    }
    // XTASK-BENCH-STAGE: a `--no-build` run in a staged tree checks the products by hash before anything else.
    let staged = if mode == Mode::NoBuild { crate::benchstage::load_verified(root)? } else { None };
    if staged_flag && staged.is_none() {
        return Err(format!("bench --staged: no {} in {} (unpack the tarball of `cargo xtask bench --stage <out.tar>` and run from it)", crate::benchstage::MANIFEST, root.display()));
    }
    STAGED.store(staged.is_some(), std::sync::atomic::Ordering::Relaxed);
    let table = fs::read_to_string(root.join("bench/budgets.tsv")).map_err(|e| format!("bench/budgets.tsv: {e}"))?;
    let mut rows: Vec<Vec<&str>> = table.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()).map(|l| l.split('\t').collect()).collect();
    // XTASK-BENCH-ROWS-COUNTERS: which C benches have a host build is a property of the whole table, not of
    // the selected rows (`--rows b/<max_ns row>` used to drop `b` from the counted runs: an empty table).
    let host_capable = host_capable_benches(&rows);
    let filter = filter_desc(only.as_deref(), rows_sel.as_ref(), affected.as_deref());
    if let Some(names) = &only {
        rows = select_only(rows, names)?;
        println!("bench: PARTIAL BENCH (not a merge bench): only {}; the full `cargo xtask bench` stays the merge bench", names.join(", "));
    }
    if let Some(base) = &affected {
        // BENCH-AFF: the build phase selects (and leaves the file for the measuring phase, which may run on
        // another host without the sources' history); a normal run selects itself.
        let path = root.join(AFFECTED_ROWS);
        let text = if mode == Mode::NoBuild {
            fs::read_to_string(&path).map_err(|e| format!("{}: {e} (run `cargo xtask bench --build-only --affected <base>` first)", path.display()))?
        } else {
            let files = crate::benchrows::changed(root, base, None, None)?;
            let (_, text, plan) = crate::benchrows::plan_for(root, &files)?;
            for w in &plan.full {
                println!("bench: --affected: FULL: {w}");
            }
            fs::create_dir_all(path.parent().unwrap_or(root)).map_err(|e| e.to_string())?;
            fs::write(&path, &text).map_err(|e| format!("{}: {e}", path.display()))?;
            text
        };
        rows_sel = crate::benchrows::parse_rows_file(&text);
        if rows_sel.is_none() {
            println!("bench: --affected selects every row (FULL; see {AFFECTED_ROWS})");
        }
    }
    if let Some(sel) = &rows_sel {
        rows = select_rows(rows, sel, affected.is_none())?;
    }
    let limits_text = fs::read_to_string(root.join("bench/host_limits.tsv")).map_err(|e| format!("bench/host_limits.tsv: {e}"))?;
    let limits = parse_limits(&limits_text)?;
    let cpu = cpu_model();
    let cycle_cpu = fs::read_to_string(root.join(CYCLE_CPUS)).map(|t| parse_cycle_cpus(&t).contains(&cpu)).unwrap_or(false);
    let cycle_limits = if cycle_cpu { parse_limits(&fs::read_to_string(root.join(CYCLE_LIMITS)).unwrap_or_default())? } else { Vec::new() };
    let gated = limits.iter().any(|l| l.cpu == cpu) || cycle_limits.iter().any(|l| l.cpu == cpu);
    if cycle_cpu {
        println!("bench: this CPU is in {CYCLE_CPUS}: ratio_host rows are DECIDED ON CYCLES (user+kernel; limits {CYCLE_LIMITS}); ns ratios and GHz are printed as advisory");
    }
    let instr_limits = parse_instr_limits(&fs::read_to_string(root.join(INSTR_LIMITS)).map_err(|e| format!("{INSTR_LIMITS}: {e}"))?)?;
    println!("machine: {}, {cpu}, kernel {}, {} (host C library)", first_line("hostname", &[]), first_line("uname", &["-r"]), first_line("ldd", &["--version"]));
    if let Some(m) = &staged {
        println!("{}", crate::benchstage::header(m));
    }
    println!("tunables: GLIBC_TUNABLES={} (both sides)", TUNABLES.get().map_or("(unset)", String::as_str));
    if gated {
        println!("bench: ratio_host rows are gated by the limits for this CPU in bench/host_limits.tsv");
    } else {
        println!("bench: NO ratio_host limits for the CPU `{cpu}` in bench/host_limits.tsv: its ratio_host rows are measured and reported, NOT gated");
    }
    let mut benches: Vec<&str> = rows.iter().filter_map(|r| r.first().copied()).collect();
    benches.dedup();
    if only.is_some() || !std::env::var("BENCH_REPEAT_LISTED").is_ok_and(|v| !v.is_empty() && v != "0") {
        // budgets.tsv lists some benchmarks in separate runs of rows (cbench_locale three times). Each
        // benchmark runs once, all its rows measured together (BENCH-TP: the repeats were 48% of a full
        // bench's lock time and only added rounds to some rows). BENCH_REPEAT_LISTED=1 restores the repeats.
        let mut seen = std::collections::BTreeSet::new();
        benches.retain(|b| seen.insert(*b));
    }
    // CI-INSTR-COUNTED-PATH: the benches that get timing rounds (all, or with `--counters-only` the `--time-only` ones).
    let timed = timed_benches(&benches, counters_only, time_only.as_deref())?;
    if niji_only && cycle_cpu && rows.iter().any(|r| r.get(2) == Some(&"ratio_host") && r.first().is_some_and(|b| timed.contains(b))) {
        return Err(format!("bench --niji-only: this CPU is in {CYCLE_CPUS}, which decides timed ratio_host rows on the libniji/glibc cycles ratio of the counted runs; --niji-only counts no glibc side (drop it, or time no ratio_host row)"));
    }
    if niji_only {
        println!("bench: --niji-only: the counted runs count libniji only (no glibc side; ratio columns `-`); instruction limits and COUNT-SPREAD are libniji's and unchanged");
    }
    NO_BUILD.store(mode == Mode::NoBuild, std::sync::atomic::Ordering::Relaxed);
    if benches.iter().any(|b| b.starts_with("cbench_")) {
        if mode == Mode::NoBuild {
            let newest = [newest_below(&root.join("crates"), &["rs", "S"]), newest_below(&root.join("csys"), &["rs", "c", "S", "h"])].into_iter().max().flatten();
            require_fresh(&root.join("target/niji/libc.a"), newest, "libc.a vs the crates/ and csys/ sources")?;
            // Performance numbers come from the shipped configuration only (fat LTO, one codegen unit).
            if crate::so::built_profile(root) != Some(crate::so::Profile::Release) {
                return Err("target/niji holds products built with the fast test profile (or of unknown profile), which are never benchmarked: run `cargo xtask bench --build-only` (or `cargo xtask so` with NIJI_FULL_PROFILE=1) first".into());
            }
        } else {
            let built = std::time::Instant::now();
            crate::so::run_so_as(root, crate::so::Profile::Release)?;
            // XTASK-SO-PRODUCT-CACHE: the bench's own phases get step lines as the product build's do.
            println!("{}", crate::steptime::line("bench/build", built.elapsed()));
        }
    }
    let host_benches: Vec<&str> = {
        let mut v: Vec<&str> = rows.iter().filter(|r| r.get(2) == Some(&"ratio_host")).filter_map(|r| r.first().copied()).collect();
        v.dedup();
        v
    };
    // Per row, the values of every round: the libniji build and the host C library (same run).
    let mut niji_rounds: BTreeMap<(String, String), Vec<f64>> = BTreeMap::new();
    let mut host_rounds: BTreeMap<(String, String), Vec<f64>> = BTreeMap::new();
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    if mode == Mode::BuildOnly {
        for b in &benches {
            if host_benches.contains(b) || counted_benches(&benches, &host_capable).contains(b) {
                host_build_cached(root, b)?;
            }
            if b.starts_with("cbench_") {
                c_build(root, b, Build::Niji)?;
            } else {
                let st = Command::new(&cargo).current_dir(root).args(["build", "-q", "--release", "-p", "niji-boundary", "--example", b]).status().map_err(|e| format!("{b}: {e}"))?;
                if !st.success() {
                    return Err(format!("{b} does not build"));
                }
            }
        }
        println!("bench: build-only: {} benchmarks built; measure with `cargo xtask bench --no-build` (timing lock)", benches.len());
        if let Some(out) = &stage_out {
            let rust: Vec<&str> = benches.iter().copied().filter(|b| !b.starts_with("cbench_")).collect();
            let exe = std::env::current_exe().map_err(|e| format!("--stage: the xtask binary: {e}"))?;
            let m = crate::benchstage::write_stage(root, out, &rust, &exe)?;
            println!("bench: {}", crate::benchstage::header(&m));
            println!("bench: wrote {}; on the timing host: mkdir <dir> && tar -xf {} -C <dir> && cd <dir> && ./xtask-bin bench --no-build --staged [--only ...|--rows ...]", out.display(), out.file_name().and_then(|n| n.to_str()).unwrap_or("<out.tar>"));
            if let Some(rf) = &base_ref {
                // XTASK-BENCH-ROWS-BASE: the same command, minus `--base`, staging `<ref>` from a temporary worktree.
                let bo = crate::benchstage::base_out(out);
                let fwd = base_args(args, &bo);
                let base = crate::benchstage::stage_base(root, rf, &bo, |wt| {
                    let st = Command::new(&cargo).current_dir(wt).args(["xtask", "bench"]).args(&fwd).status().map_err(|e| format!("--base: cargo xtask bench in {}: {e}", wt.display()))?;
                    if st.success() { Ok(()) } else { Err(format!("--base {rf}: `cargo xtask bench {}` failed in the base worktree ({st})", fwd.join(" "))) }
                })?;
                println!("bench: staged two trees: current {} (commit {}); base {} (commit {}, from --base {rf})", out.display(), m.commit, bo.display(), base.commit);
                if base.commit == m.commit {
                    println!("bench: NOTE: both trees were built from the same commit");
                }
            }
        }
        return Ok(());
    }
    if mode == Mode::NoBuild {
        let rs_new = newest_below(&root.join("crates"), &["rs"]);
        for b in &benches {
            if b.starts_with("cbench_") {
                require_fresh(&root.join(format!("target/niji/bench/{b}")), mtime(&root.join(format!("bench/c/{b}.c"))).max(mtime(&root.join("target/niji/libc.a"))), "libniji build of the bench")?;
            } else {
                require_fresh(&root.join(format!("target/release/examples/{b}")), rs_new, "Rust example vs the crates/ sources")?;
            }
        }
    }
    if let Some(dir_a) = &ab_from {
        // AB-BENCH: A1 B A2 B per round, one slot; --runs N rounds (default 5); no host C library, no budgets.
        if mode != Mode::NoBuild {
            return Err("bench: --ab-from measures prebuilt trees: use it with --no-build (both trees built with `--build-only`)".into());
        }
        let settle = settle_secs(std::env::var("BENCH_SETTLE_SECS").ok().as_deref());
        return crate::abbench::run_ab(root, dir_a, &benches, runs, settle);
    }
    // TOOLS-5 / CI-INSTR-COUNTED-PATH: `--counters-only` runs no timing round but those of `--time-only` benches; the
    // counted runs and every check on them (instruction limits, COUNT-SPREAD, a non-empty table) are the same as in
    // a timed run.
    if counters_only {
        println!("bench: --counters-only: timing rounds for {}; every selected bench is counted and its instruction limits checked", if timed.is_empty() { "no bench".to_string() } else { format!("{} only (--time-only)", timed.join(", ")) });
    }
    let settle = if timed.is_empty() { 0 } else { settle_secs(std::env::var("BENCH_SETTLE_SECS").ok().as_deref()) };
    if settle > 0 {
        println!("bench: settling {settle} s idle before the first round (BENCH_SETTLE_SECS)");
        std::thread::sleep(std::time::Duration::from_secs(settle));
    }
    let adaptive = !fixed && runs > ROUNDS_FIRST;
    let settle_parity = std::env::var("BENCH_SETTLE_PARITY").map_or(true, |v| v != "0");
    let mut rounds_run: BTreeMap<String, usize> = BTreeMap::new();
    let mut bench_secs: BTreeMap<String, f64> = BTreeMap::new();
    let started = std::time::Instant::now();
    for (i, b) in timed.iter().enumerate() {
        // TOOLS-9 (BENCH_YIELD): between two bench programs a long run lets a waiting priority job go first
        // (`slots --yield`, run as $BENCH_YIELD_CMD). Exit 10 = it yielded (the machine was used meanwhile): settle again.
        if i > 0 && yield_point(std::env::var("BENCH_YIELD_CMD").ok().as_deref()) && settle > 0 {
            println!("bench: yielded to a priority job; settling {settle} s idle again");
            std::thread::sleep(std::time::Duration::from_secs(settle));
        }
        let bench_started = std::time::Instant::now();
        let ratio = host_benches.contains(b);
        let host_exe = if ratio { Some(host_build_cached(root, b)?) } else { None };
        let niji_exe = if b.starts_with("cbench_") { Some(if mode == Mode::NoBuild { root.join(format!("target/niji/bench/{b}")) } else { c_build(root, b, Build::Niji)? }) } else { None };
        let mut upto = if !ratio { 0 } else if adaptive { ROUNDS_FIRST } else { runs };
        let mut round = 0usize;
        loop {
            if round > upto {
                if ratio && adaptive && upto < runs && !bench_settled(b, &rows, &limits, &cpu, settle_parity, &niji_rounds, &host_rounds) {
                    upto = runs;
                } else {
                    break;
                }
            }
            if let Some(h) = &host_exe {
                let out = bench_output(&mut c_command(b, h)).map_err(|e| format!("{b} (host): {e}"))?;
                if !out.status.success() {
                    return Err(format!("{b} (host) failed:\n{}", String::from_utf8_lossy(&out.stderr)));
                }
                if round > 0 {
                    for (name, v) in parse_rows(b, &out.stdout)? {
                        host_rounds.entry((b.to_string(), name)).or_default().push(v);
                    }
                }
            }
            let out = match &niji_exe {
                Some(e) => bench_output(&mut c_command(b, e)).map_err(|e| format!("{b}: {e}"))?,
                // A Rust bench inherits the caller's environment; `--tunables` reaches it too (D-X.39).
                None if mode == Mode::NoBuild => with_tunables(Command::new(root.join(format!("target/release/examples/{b}")))).current_dir(root).output().map_err(|e| format!("{b}: {e}"))?,
                None => with_tunables(Command::new(&cargo))
                    .current_dir(root)
                    .args(["run", "-q", "--release", "-p", "niji-boundary", "--example", b])
                    .output()
                    .map_err(|e| format!("{b}: {e}"))?,
            };
            if !out.status.success() {
                return Err(format!("{b} failed:\n{}", String::from_utf8_lossy(&out.stderr)));
            }
            if round > 0 || !ratio {
                for (name, v) in parse_rows(b, &out.stdout)? {
                    niji_rounds.entry((b.to_string(), name)).or_default().push(v);
                }
            }
            round += 1;
        }
        rounds_run.insert(b.to_string(), upto);
        bench_secs.insert(b.to_string(), bench_started.elapsed().as_secs_f64());
    }
    if !timed.is_empty() {
        println!(
            "bench: {} benchmarks, {} rounds for the ratio_host ones, took {:.0} s",
            timed.len(),
            if adaptive { format!("{ROUNDS_FIRST} to {runs} (adaptive)") } else { runs.to_string() },
            started.elapsed().as_secs_f64()
        );
        println!("{}", crate::steptime::line("bench/rounds", started.elapsed()));
        if adaptive {
            let settled = rows.iter().filter(|r| r.get(2) == Some(&"ratio_host") && rounds_run.get(r[0]) == Some(&ROUNDS_FIRST)).count();
            let full = rows.iter().filter(|r| r.get(2) == Some(&"ratio_host") && rounds_run.get(r[0]) == Some(&runs)).count();
            println!("rounds: {settled} rows settled at {ROUNDS_FIRST}, {full} ran {runs}");
        } else {
            println!("rounds: fixed {runs} (BENCH_ROUNDS_FIXED or --runs)");
        }
    }
    let host = HostLimits { limits: &limits, cpu: &cpu, cycle_cpu };
    let Judged { mut failures, mut known, pending, out_tsv, ratio_rows, target_misses, ungated, timed_rows, untimed_rows } = judge_rows(&rows, &timed, &niji_rounds, &host_rounds, &host)?;
    // XTASK-BENCH-OUTPUTS: never into a staged tree's products (`out_dir`).
    let dir = out_dir(root)?;
    if !timed.is_empty() {
        // A run that timed nothing (`--counters-only` alone) leaves the timing files of an earlier timing run as they are.
        let path = dir.join("ratio_host.tsv");
        fs::write(&path, out_tsv).map_err(|e| format!("{}: {e}", path.display()))?;
        // Every round of every ratio_host row, so the adaptive rule can be replayed on real data.
        let mut rounds_tsv = String::from("bench\trow\tround\tniji_ns\thost_ns\n");
        for (key, lv) in &niji_rounds {
            if let Some(hv) = host_rounds.get(key) {
                for (i, (l, h)) in lv.iter().zip(hv).enumerate() {
                    rounds_tsv.push_str(&format!("{}\t{}\t{}\t{l}\t{h}\n", key.0, key.1, i + 1));
                }
            }
        }
        let times: String = timed.iter().map(|b| format!("{b}\t{}\t{:.1}\n", rounds_run.get(*b).copied().unwrap_or(0), bench_secs.get(*b).copied().unwrap_or(0.0))).collect();
        let tpath = dir.join("bench_times.tsv");
        fs::write(&tpath, format!("bench\trounds\tseconds\n{times}")).map_err(|e| format!("{}: {e}", tpath.display()))?;
        let path = dir.join("rounds.tsv");
        fs::write(&path, rounds_tsv).map_err(|e| format!("{}: {e}", path.display()))?;
        println!("bench: ratio_host.tsv, rounds.tsv and bench_times.tsv in {}", dir.display());
        println!(
            "\nbench: {ratio_rows} ratio_host rows, {target_misses} above the target {TARGET} (informational), {ungated} not gated{}",
            if gated { "" } else { " (no limits for this CPU)" }
        );
    }
    // ICOUNT-LIMITS: rows with an instruction limit for this CPU are gated on the counted run, so that run happens
    // whether or not --counters was given, and a counted run that fails is then a bench failure.
    let selected: std::collections::BTreeSet<(String, String)> = rows.iter().filter(|r| r.len() > 1).map(|r| (r[0].to_string(), r[1].to_string())).collect();
    let instr_gated = instr_limits.iter().any(|l| l.applies(&cpu) && selected.contains(&(l.bench.clone(), l.row.clone())));
    let mut cells: BTreeMap<(String, String), CycleCell> = BTreeMap::new();
    let mut limited = 0usize;
    if counters || instr_gated || !pending.is_empty() {
        let names = counted_benches(&benches, &host_capable);
        let ns: BTreeMap<(String, String), f64> = niji_rounds
            .iter()
            .filter_map(|(k, lv)| host_rounds.get(k).and_then(|hv| ratio_stats(lv, hv)).map(|(m, _)| (k.clone(), m)))
            .collect();
        let counted_at = std::time::Instant::now();
        let counted = counted_table(root, &names, mode == Mode::NoBuild, &ns, niji_only);
        println!("{}", crate::steptime::line("bench/counters", counted_at.elapsed()));
        match counted {
            Ok(c) => {
                let check = CountCheck { limits: &instr_limits, cpu: &cpu, selected: &selected, counted: &names, filter: counters.then_some(filter.as_str()), counters_only };
                let v = counted_failures(&c, &check);
                limited = v.limited;
                if counters_only && v.spread == 0 {
                    // The repeat test of the counts (`--counters-only --count-runs N`, BUILD-REPRODUCIBLE-PATHS).
                    println!("bench: COUNT-SPREAD ok: {} rows with an instruction limit repeated within max(2, 2%) over {} counted runs", v.spread_rows, COUNT_RUNS.load(std::sync::atomic::Ordering::Relaxed));
                }
                failures.extend(v.failures);
                cells = c.cyc;
            }
            Err(e) if instr_gated => failures.push(format!("instruction limits ({INSTR_LIMITS}) could not be checked: counters table failed: {e}")),
            Err(e) if counters_only => failures.push(format!("bench --counters-only: the counted runs failed: {e}")),
            Err(e) if !pending.is_empty() => println!("bench: counters table failed: {e}; the cycles CPU's rows fall back to their ns limits"),
            Err(e) => println!("bench: counters table failed (not a bench failure): {e}"),
        }
    }
    if !pending.is_empty() {
        println!("\nratio_host decisions on CYCLES ({CYCLE_CPUS}; cycles = user+kernel; ns ratio and GHz advisory, TIME STAYS WATCHED):");
        println!("  {:<44} {:>7} {:>7} {:>7}  {:>5} {:>5}  {:<26} verdict", "row", "cycles", "limit", "ns", "GHz L", "GHz G", "decided on");
        let mut cyc_ungated = 0usize;
        let mut dec = String::from("bench\trow\tmetric\tns_ratio\tcycles_ratio\tghz_l\tghz_g\tlimit\tverdict\n");
        let f = |x: Option<f64>, p: usize| x.map_or("-".to_string(), |v| format!("{v:.p$}"));
        for (bench, name, med, worst) in &pending {
            let key = (bench.clone(), name.clone());
            let cell = cells.get(&key);
            let (metric, lim, verdict, fail, kn) = decide_cycles((bench, name), (*med, *worst), limit_for(&limits, &cpu, bench, name), cell, limit_for(&cycle_limits, &cpu, bench, name));
            if verdict == "not gated" {
                cyc_ungated += 1;
            }
            failures.extend(fail);
            known.extend(kn);
            let c = cell.copied().unwrap_or_default();
            println!("  {:<44} {:>7} {:>7} {med:>7.3}  {:>5} {:>5}  {metric:<26} {verdict}", format!("{bench}/{name}"), f(c.ratio, 3), f(lim, 3), f(c.ghz_l, 2), f(c.ghz_g, 2));
            dec.push_str(&format!("{bench}\t{name}\t{metric}\t{med:.3}\t{}\t{}\t{}\t{}\t{verdict}\n", f(c.ratio, 3), f(c.ghz_l, 3), f(c.ghz_g, 3), f(lim, 3)));
        }
        println!("bench: {} rows decided on the cycles CPU's limits, {cyc_ungated} not gated (no cycle or ns limit)", pending.len() - cyc_ungated);
        let path = dir.join("decision.tsv");
        fs::write(&path, dec).map_err(|e| format!("{}: {e}", path.display()))?;
    }
    if failures.is_empty() && known.is_empty() {
        println!("{}", met_line(&benches, &timed, timed_rows, untimed_rows, limited, only.is_some()));
        return Ok(());
    }
    let mut msg = String::from("bench: budget regressions:");
    for f in &failures {
        msg.push_str(&format!("\n  {f}"));
    }
    for k in &known {
        msg.push_str(&format!("\n  {k}"));
    }
    Err(msg)
}
