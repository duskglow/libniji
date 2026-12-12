//! `cargo xtask plants <file> --dir <new-dir> [--timeout <secs>] [--prepare-timeout <secs>] [--copies <n>|auto] [--warm <dir>|--cold]`: run a story's plants (mutations
//! that its tests must catch) the one way the rules ask for, instead of a hand-written script per
//! story (XTASK-PLANTS; `docs/plants.md`).
//!
//! It removes four failure classes that repeated in hand-written plants scripts:
//! - a reused copy directory (rsync restores old mtimes, so cargo skipped the rebuild and tested a
//!   stale mutant): `--dir` must not exist, and nothing in it is ever deleted; the one copy that is reused, the role's
//!   warm copy (PLANTS-WARM-COPY), is synced by content with fresh mtimes ([`sync_warm`]);
//! - a copy without the products (`cargo xtask so` is run in the copy before the baseline);
//! - a products test run against the baseline products, blind to the mutant (XTASK-PLANTS-PRODUCTS-REBUILD: the
//!   products are rebuilt with each plant whose command may use them, see [`cmd_uses_products`]);
//! - an unanchored pattern that mutated the wrong site (every plant must change exactly one site,
//!   and a plant on a `.S` file must name its `niji_machine_<fn>:` label);
//! - a script that always exits 0 (any SURVIVED exits 1; a failed baseline exits 2);
//! - a copy missing a source file a test needs: after the copy every source path (`git ls-files`, tracked
//!   and untracked-not-ignored, in a git work tree; every file and symlink outside `/target` and
//!   `/fuzz/target` in a synced role, which has no `.git`) must exist in it, else the run is refused.
//!
//! A `--dir` under `/dev/shm` prints WARN-DEV-SHM: a test that mounts its own `/dev` or `/dev/shm`
//! hides such a copy (XTASK-PLANTS-TRACKED-COPY: `nscache_mode.sh` binds the copy back; the
//! `nodev` phase of `posixipc_run.sh` cannot).
//!
//! The plants file has one plant per line (blank lines and `#` comments are skipped):
//! `id | path | pattern | cmd | msg:<regex>` or `id | path | pattern | cmd | equivalent:<reason>`,
//! fields separated by ` | ` (space, bar, space). `pattern` is `lit:<old> ==> <new>` (a literal
//! that must occur exactly once) or `perl:s/<re>/<replacement>/<flags>` (applied by `perl`, which
//! must match exactly once; no `g` or `r` flag). `cmd` runs with `sh -c` in the copy's root.
//!
//! Everything is written under `--dir` (the copy in `<dir>/src` and the logs in `<dir>/logs`), except the warm copy.
//!
//! PLANTS-COPIES: `--copies <n>` runs the plants in `n` tree copies at the same time (`<dir>/src-2`, `<dir>/logs-2`, ...),
//! plant `i` in copy `i % n` ([`distribute`]); each copy builds and runs the baselines of its own plants, and the verdicts
//! and `results.txt` come out in the plants file's order, as a serial run's. The default, `auto`, is two copies when the
//! RAM this job may use holds two and the slot's CPUs or the file's plants make the split pay ([`auto_copies`],
//! [`ram_limit`]), else one.
//!
//! PLANTS-WARM-COPY: copy `k` runs in the role's warm copy `<warm>/copy-<k>` when no other run holds it (its `flock`),
//! instead of a cold copy in `--dir`: the cargo cache stays, so the baseline build costs what the change since the last
//! run costs, not a build from nothing. Before use the warm copy is brought to the tree by content ([`sync_warm`]: a
//! changed file gets a fresh mtime, a path the tree lacks goes, `target/` keeps cargo's cache only,
//! [`prune_to_cargo_cache`]). `<warm>` is `--warm <dir>`, else [`default_warm`]; `--cold` makes every copy cold. The
//! logs and `results.txt` stay in `--dir`.

use std::fs;
use std::io::Write as _;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::time::Instant;

mod clock;
mod reach;
mod reset;
use clock::End;
use reach::Reader;

mod judge;
mod parse;
mod exec;
mod copies;
mod skips;
#[cfg(test)]
mod tests;

pub(crate) use self::judge::*;
pub(crate) use self::parse::*;
pub(crate) use self::exec::*;
pub(crate) use self::copies::*;

/// Exit status: every plant CAUGHT (or EQUIVALENT).
const EXIT_OK: u8 = 0;
/// Exit status: at least one plant SURVIVED, or a step failed after the baseline.
const EXIT_SURVIVED: u8 = 1;
/// Exit status: the product build or a baseline command failed on the unmutated copy.
const EXIT_BASELINE: u8 = 2;
/// Exit status: the input was refused (usage, plants file, an ambiguous plant, an existing `--dir`).
const EXIT_REFUSED: u8 = 3;

/// The default limit for one command, in seconds (a mutant may loop forever). The project's per-plant limit
/// (owner, 2026-11-05): `--timeout 600`.
const DEFAULT_TIMEOUT: u64 = 600;

/// The default limit for the product build (`cargo xtask so`, baseline and per plant), in seconds. It is
/// separate from [`DEFAULT_TIMEOUT`]: that one decides CAUGHT-by-hang for a mutant's tests, and a traced cold
/// build takes longer than it on a slow host. A build that runs into this limit says nothing about the mutant.
const DEFAULT_PREPARE_TIMEOUT: u64 = 3600;

/// How a command ended, for a message: a timeout is named with its limit and the flag that sets it.
fn ended(end: End, limit: u64, flag: &str) -> String {
    match end {
        End::Limit => format!("timed out after {limit} s ({flag} <secs>)"),
        End::Exited(rc) => format!("rc {rc}"),
    }
}

/// A plant's command ended at its limit: the one wording for its verdict and its catcher.
fn past_limit(cmd: &str, limit: u64) -> String {
    format!("`{cmd}` timed out after {limit} s (--timeout <secs>; time lost waiting for a CPU not counted)")
}

/// The plants a baseline step serves: every plant of the layout for a product build, else those whose command it is.
fn baseline_plants<'a>(plants: &'a [Plant], layouts: &[crate::hotlists::Layout], layout: crate::hotlists::Layout, argv: &[String], build: bool) -> Vec<&'a str> {
    plants.iter().zip(layouts).filter(|(p, l)| **l == layout && (build || sh(&p.cmd) == argv)).map(|(p, _)| p.id.as_str()).collect()
}

/// How a plant is expected to be judged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Expect {
    /// `msg:<regex>`: a failing `cmd` whose log matches the extended regular expression.
    Msg(String),
    /// `equivalent:<reason>`: the mutant behaves like the original by design.
    Equivalent(String),
    /// Neither: caught by exit status alone (WARN-RC-ONLY).
    RcOnly,
}

/// How a plant changes its file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pattern {
    /// `lit:<old> ==> <new>`.
    Literal { old: String, new: String },
    /// `perl:<s/// expression>`.
    Perl(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plant {
    pub id: String,
    pub path: String,
    pub pattern: Pattern,
    pub cmd: String,
    pub expect: Expect,
    /// PLANTS-UNGROUPED-MUTANTS: the plant is marked `layout:traced` (its command measures the start-up layout).
    /// A command that names a layout test is traced without the mark ([`targets_layout`]).
    pub layout: bool,
    /// PLANTS-SKIP-NOT-CAUGHT: the test sets whose skip under the mutant the plants file declares expected
    /// (`skips:<set>[,<set>...]`): a plant not caught only because they skipped is WARN-SKIP, not SURVIVED.
    pub skips: Vec<String>,
}

/// The verdict on one plant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Caught,
    /// Caught only because its command ran into the limit (time spent waiting for a CPU not counted).
    CaughtTimeout,
    Survived,
    Equivalent,
    WarnRcOnly,
    WarnNoMsg,
    /// The product build for the mutant ran into the prepare timeout: the mutant was not tested.
    BuildTimeout,
    /// Not caught because the tests that would catch it skipped, as the plants file declares expected
    /// (PLANTS-SKIP-NOT-CAUGHT: a skip is not a catch).
    WarnSkip,
}

impl Verdict {
    pub fn label(self) -> &'static str {
        match self {
            Verdict::Caught => "CAUGHT",
            Verdict::CaughtTimeout => "CAUGHT (timeout)",
            Verdict::Survived => "SURVIVED",
            Verdict::Equivalent => "EQUIVALENT",
            Verdict::WarnRcOnly => "WARN-RC-ONLY",
            Verdict::WarnNoMsg => "WARN-NO-MSG",
            Verdict::BuildTimeout => "BUILD-TIMEOUT",
            Verdict::WarnSkip => "WARN-SKIP",
        }
    }
}

/// One run: the tree to copy, the plants, the new directory, the command that builds the
/// products in the copy (`cargo xtask so`; the unit tests use a toy tree without one), and which
/// plants' commands use the products (given the copy; [`plants_use_products`]).
pub struct Config {
    pub src: PathBuf,
    /// The plants file as read: `<dir>/results.txt` is this text with the results appended.
    pub text: String,
    pub plants: Vec<Plant>,
    pub dir: PathBuf,
    pub prepare: Vec<String>,
    pub timeout: u64,
    /// The limit for `prepare` (the product build), apart from `timeout`.
    pub prepare_timeout: u64,
    pub uses_products: fn(&Path, &[Plant]) -> Vec<bool>,
    /// PLANTS-PRODUCTS-ONCE: which plants' commands may read the products at all ([`plants_read_products`]); a plant
    /// that uses them reads them, whatever this says.
    pub reads_products: fn(&Path, &[Plant]) -> Vec<bool>,
    /// SO-MUTANT-PRODUCTS: per plant, the product groups its command reads (`so --products`), `None` when unsure
    /// (every product is rebuilt with its mutant), [`plants_narrow`].
    pub narrow: fn(&Path, &[Plant]) -> Vec<Option<String>>,
    /// PLANTS-COPIES: how many tree copies run plants at the same time (1: serial); `--copies`, default
    /// [`auto_copies`].
    pub copies: usize,
    /// PLANTS-WARM-COPY: the role's warm copies, `<warm>/copy-<k>` (each locked by `<warm>/copy-<k>.lock` for one run
    /// at a time); `None`: every copy is cold, in `--dir` (`--cold`). Default [`default_warm`].
    pub warm: Option<PathBuf>,
    /// PLANTS-ONE-BASELINE: keeps a copy's finished baseline products as `<dir>/<name>` (given the copy's root), for
    /// [`Config::restore`] into another copy; the number of products. [`so_snapshot`] for `cargo xtask so`.
    pub snapshot: fn(&Path, &str, &Path) -> Result<usize, String>,
    /// PLANTS-ONE-BASELINE: puts `<dir>/<name>` of [`Config::snapshot`] into a copy that holds no products, every file
    /// checked; on an error the copy builds its own. [`so_restore`] for `cargo xtask so`.
    pub restore: fn(&Path, &str, &Path) -> Result<usize, String>,
}

/// `cargo xtask plants`: parse the arguments and run.
pub fn main(root: &Path, args: &[String]) -> ExitCode {
    match parse_args(root, args) {
        Ok(cfg) => {
            let release = release_warnings(&cfg.plants);
            for w in &release {
                println!("{w}");
            }
            let out = run(&cfg);
            // The rules ask for every WARN line in the hand-back: repeat them together at the end.
            let mut warns: Vec<String> = out.verdicts.iter().filter(|(_, v)| matches!(v, Verdict::WarnRcOnly | Verdict::WarnNoMsg | Verdict::WarnSkip)).map(|(id, v)| format!("{id} {}", v.label())).collect();
            warns.extend(cfg.plants.iter().filter(|p| builds_release(&p.cmd)).map(|p| format!("{} WARN-RELEASE", p.id)));
            if !warns.is_empty() {
                println!("plants: WARN lines for the hand-back: {}", warns.join(", "));
            }
            ExitCode::from(out.code)
        }
        Err(e) => {
            eprintln!("xtask plants: REFUSED: {e}");
            ExitCode::from(EXIT_REFUSED)
        }
    }
}

const USAGE: &str = "usage: cargo xtask plants <plants-file> --dir <new-directory> [--timeout <secs>] [--prepare-timeout <secs>] [--copies <n>|auto] [--warm <dir>|--cold]";

fn parse_args(root: &Path, args: &[String]) -> Result<Config, String> {
    let (mut file, mut dir, mut timeout, mut prepare_timeout) = (None, None, DEFAULT_TIMEOUT, DEFAULT_PREPARE_TIMEOUT);
    // `None`: auto.
    let mut copies: Option<usize> = None;
    // `None`: the default ([`default_warm`]); `Some(None)`: `--cold`.
    let mut warm: Option<Option<PathBuf>> = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--dir" => dir = Some(PathBuf::from(it.next().ok_or("--dir needs a directory")?)),
            "--warm" => warm = Some(Some(PathBuf::from(it.next().ok_or("--warm needs a directory")?))),
            "--cold" => warm = Some(None),
            "--copies" => {
                copies = match it.next().map(String::as_str) {
                    Some("auto") => None,
                    v => Some(v.and_then(|c| c.parse().ok()).filter(|c| (1..=8).contains(c)).ok_or("--copies needs a number from 1 to 8, or auto")?),
                }
            }
            "--timeout" => timeout = it.next().and_then(|t| t.parse().ok()).filter(|t| *t > 0).ok_or("--timeout needs a positive number of seconds")?,
            "--prepare-timeout" => prepare_timeout = it.next().and_then(|t| t.parse().ok()).filter(|t| *t > 0).ok_or("--prepare-timeout needs a positive number of seconds")?,
            s if s.starts_with('-') => return Err(format!("unknown option {s} ({USAGE})")),
            s if file.is_none() => file = Some(PathBuf::from(s)),
            s => return Err(format!("unexpected argument {s} ({USAGE})")),
        }
    }
    let file = file.ok_or(USAGE)?;
    let dir = dir.ok_or(format!("--dir is required: a NEW directory in RAM, e.g. /dev/shm/claude/<story>/plants-<n> ({USAGE})"))?;
    let text = fs::read_to_string(&file).map_err(|e| format!("cannot read {}: {e}", file.display()))?;
    let absolute = |p: PathBuf| -> Result<PathBuf, String> { Ok(if p.is_absolute() { p } else { std::env::current_dir().map_err(|e| e.to_string())?.join(p) }) };
    let dir = absolute(dir)?;
    let warm = match warm {
        None => default_warm(&dir, root),
        Some(w) => w.map(absolute).transpose()?,
    };
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let plants = parse_plants(&text)?;
    let copies = copies.unwrap_or_else(|| {
        let limit = ram_limit();
        let cpus = std::thread::available_parallelism().map_or(1, usize::from);
        let n = auto_copies(limit, cpus, plants.len(), || plants_read_products(root, &plants).contains(&true));
        let gib = |b: u64| format!("{:.1} GiB", b as f64 / (1u64 << 30) as f64);
        println!("plants: --copies auto: {n} (RAM this job may use: {}; one copy needs up to {}; {cpus} CPUs, {} plants; --copies <n> overrides)", limit.map_or("unknown".into(), gib), gib(COPY_PEAK_BYTES), plants.len());
        n
    });
    Ok(Config { src: root.to_path_buf(), plants, text, dir, prepare: vec![cargo, "xtask".into(), "so".into()], timeout, prepare_timeout, uses_products: plants_use_products, reads_products: plants_read_products, narrow: plants_narrow, copies, warm, snapshot: so_snapshot, restore: so_restore })
}

/// The whole run: refuse what cannot be trusted, then one worker per copy (PLANTS-COPIES; one copy is the serial run),
/// each copying the tree, building, running the baselines of its plants, then each of its plants; the verdicts merged in
/// the plants file's order.
pub fn run(cfg: &Config) -> Outcome {
    if cfg.dir.exists() {
        return refused(format!("{} exists: a plants run needs a NEW directory (no reuse, no delete)", cfg.dir.display()));
    }
    if cfg.dir.starts_with(&cfg.src) {
        return refused(format!("{} is inside the tree it copies", cfg.dir.display()));
    }
    if let Some(warm) = &cfg.warm
        && (warm.starts_with(&cfg.src) || cfg.src.starts_with(warm) || cfg.dir.starts_with(warm) || warm.starts_with(&cfg.dir)) {
            return refused(format!("the warm copies' directory {} overlaps the tree {} or --dir {} (--warm <dir> elsewhere, or --cold)", warm.display(), cfg.src.display(), cfg.dir.display()));
        }
    if let Err(e) = check_all(&cfg.src, &cfg.plants) {
        return refused(e);
    }
    if on_ram(&cfg.dir) == Some(false) {
        println!("plants: WARN-NOT-RAM: {} is not on tmpfs or zram (plant copies belong in RAM: /dev/shm/claude/<story>/ or /mnt/zram/claude/<story>/)", cfg.dir.display());
    }
    if cfg.dir.starts_with("/dev/shm") {
        println!("plants: WARN-DEV-SHM: {} is under /dev/shm: a test that mounts its own /dev or /dev/shm cannot see the copy (posixipc_products; nscache_mode.sh binds it back)", cfg.dir.display());
    }
    if let Some(parent) = cfg.dir.parent()
        && let Err(e) = fs::create_dir_all(parent) {
            return refused(format!("cannot create {}: {e}", parent.display()));
        }
    // `create_dir` (not `_all`) fails if the directory appeared meanwhile: still no reuse.
    if let Err(e) = fs::create_dir(&cfg.dir) {
        return refused(format!("cannot create {}: {e}", cfg.dir.display()));
    }
    // PLANTS-PRODUCTS-ONCE: what each plant needs from the products, judged on the source tree (each copy is a copy of
    // it), decides which copies build them.
    let traced: Vec<bool> = cfg.plants.iter().map(|p| plant_traced(&cfg.src, p)).collect();
    let needs = needs(&cfg.plants, &(cfg.uses_products)(&cfg.src, &cfg.plants), &(cfg.reads_products)(&cfg.src, &cfg.plants), &traced);
    // PLANTS-NO-PRODUCTS-REBUILD: a plant whose file reaches no product says why its products are not rebuilt.
    for ((p, n), t) in cfg.plants.iter().zip(&needs).zip(&traced) {
        if let Some(why) = crate::affected::reaches_no_product(&p.path).filter(|_| n.reads || affected_run(&p.cmd)) {
            println!("plants: {}: products: not rebuilt with the mutant: {} reaches no product ({why}); layout {}", p.id, p.path, if *t { "traced (its command's selection measures the layout)" } else { "ungrouped" });
        }
    }
    let unoptimised = cfg.plants.iter().filter(|p| xtask_unoptimised(&p.cmd).is_some()).count();
    if unoptimised > 0 {
        println!("plants: xtask tests: {unoptimised} of {} plants run a filtered `cargo test -p xtask`: each such command gets `--config {XTASK_TEST_CONFIG}` (D-X.212; the gate's profile is unchanged) while its baseline passes with tests of at most {XTASK_UNOPT_TEST_SECS} s", cfg.plants.len());
    }
    let shares = assign(&needs, cfg.copies);
    let builders = shares.iter().filter(|s| s.iter().any(|&i| needs[i].reads)).count();
    println!("plants: products: {} of {} plants read them, {} rebuilt with their mutant; built in {builders} of {} copies", needs.iter().filter(|n| n.reads).count(), needs.len(), needs.iter().filter(|n| n.mutant).count(), shares.len());
    let abort = std::sync::atomic::AtomicBool::new(false);
    // PLANTS-ONE-BASELINE: the layouts each copy builds baseline products of (as `run_copy` decides).
    let builds: Vec<Vec<crate::hotlists::Layout>> = shares
        .iter()
        .map(|s| {
            let layout = |i: usize| if traced[i] { crate::hotlists::Layout::Traced } else { crate::hotlists::Layout::Ungrouped };
            [crate::hotlists::Layout::Ungrouped, crate::hotlists::Layout::Traced].into_iter().filter(|l| s.iter().any(|&i| needs[i].reads && layout(i) == *l)).collect()
        })
        .collect();
    let shared = Baselines::new(cfg.dir.join("baseline-products"), &builds);
    let runs: Vec<CopyRun> = if shares.len() == 1 {
        vec![run_copy(cfg, 0, &shares[0], &needs, &traced, &abort, &shared)]
    } else {
        let sizes: Vec<String> = shares.iter().map(|s| s.len().to_string()).collect();
        println!("plants: {} copies, running at the same time (plants each: {}; the plants file's order is kept in the results)", shares.len(), sizes.join(", "));
        std::thread::scope(|s| {
            let handles: Vec<_> = shares.iter().enumerate().map(|(k, share)| {
                let (abort, needs, traced, shared) = (&abort, &needs, &traced, &shared);
                s.spawn(move || {
                    let r = run_copy(cfg, k, share, needs, traced, abort, shared);
                    shared.ended(k);
                    r
                })
            }).collect();
            handles.into_iter().map(|h| h.join().unwrap_or(CopyRun { stop: Some(EXIT_SURVIVED), aborted: false, plants: Vec::new(), failed: true })).collect()
        })
    };
    merge(cfg, shares.len(), runs)
}

/// The run's outcome from its copies' (PLANTS-COPIES): verdicts and result lines in the plants file's order. A copy that
/// stopped decides the exit status as a serial run's stop would (refused 3, then baseline 2, then 1), and, as there, no
/// summary or `results.txt` follows.
fn merge(cfg: &Config, copies: usize, runs: Vec<CopyRun>) -> Outcome {
    let mut judged: Vec<(usize, Option<Verdict>, String)> = runs.iter().flat_map(|r| r.plants.iter().cloned()).collect();
    judged.sort_by_key(|(i, _, _)| *i);
    let verdicts: Vec<(String, Verdict)> = judged.iter().filter_map(|(i, v, _)| v.map(|v| (cfg.plants[*i].id.clone(), v))).collect();
    let stops: Vec<u8> = runs.iter().filter(|r| !r.aborted).filter_map(|r| r.stop).collect();
    if !stops.is_empty() {
        let code = [EXIT_REFUSED, EXIT_BASELINE].into_iter().find(|c| stops.contains(c)).unwrap_or(EXIT_SURVIVED);
        if copies > 1 {
            println!("plants: stopped (a copy stopped; see its lines above), exit {code}");
        }
        return Outcome { code, verdicts };
    }
    let failed = runs.iter().any(|r| r.failed || r.aborted);
    if copies > 1 {
        // The copies' lines interleave: the verdicts again, in the file's order.
        for (i, v, _) in &judged {
            println!("plants: {}: {}", cfg.plants[*i].id, v.map_or("ERROR", Verdict::label));
        }
    }
    let results: Vec<String> = judged.into_iter().map(|(_, _, line)| line).collect();
    let count = |v: Verdict| verdicts.iter().filter(|(_, x)| *x == v).count();
    let survived = count(Verdict::Survived);
    let summary = format!(
        "{} plants: {} CAUGHT, {} CAUGHT (timeout), {} SURVIVED, {} EQUIVALENT, {} WARN-RC-ONLY, {} WARN-NO-MSG, {} WARN-SKIP, {} BUILD-TIMEOUT{}",
        cfg.plants.len(),
        count(Verdict::Caught),
        count(Verdict::CaughtTimeout),
        survived,
        count(Verdict::Equivalent),
        count(Verdict::WarnRcOnly),
        count(Verdict::WarnNoMsg),
        count(Verdict::WarnSkip),
        count(Verdict::BuildTimeout),
        if failed { ", and errors (see above)" } else { "" }
    );
    println!("plants: {summary}");
    let record = cfg.dir.join("results.txt");
    let mut failed = failed;
    if let Err(e) = write_fresh(&record, &with_results(&cfg.text, &summary, &results)) {
        println!("plants: ERROR: cannot write {}: {e}", record.display());
        failed = true;
    } else {
        println!("plants: the plants file with these results: {} (commit it as handoff/<STORY>-plants.txt)", record.display());
    }
    let code = if survived > 0 || count(Verdict::BuildTimeout) > 0 || failed { EXIT_SURVIVED } else { EXIT_OK };
    Outcome { code, verdicts }
}

/// One copy (`k` from 0): `<dir>/src` and `<dir>/logs` for the first, `<dir>/src-<k+1>` and `<dir>/logs-<k+1>` for the
/// others; copy the tree, build, run the baseline of each distinct command of its plants, then each of its plants
/// (`share`, indices into the plants file). It stops before its next step when `abort` is set (another copy stopped).
fn run_copy(cfg: &Config, k: usize, share: &[usize], needs: &[Need], traced: &[bool], abort: &std::sync::atomic::AtomicBool, shared: &Baselines) -> CopyRun {
    // SO-MUTANT-PRODUCTS: the groups each plant's command reads, judged on the source tree.
    let narrow = (cfg.narrow)(&cfg.src, &cfg.plants);
    use std::sync::atomic::Ordering;
    let (cold, logs) = if k == 0 { (cfg.dir.join("src"), cfg.dir.join("logs")) } else { (cfg.dir.join(format!("src-{}", k + 1)), cfg.dir.join(format!("logs-{}", k + 1))) };
    // The first copy's lines read as a serial run's; another copy's say which copy.
    let pre = if k == 0 { "plants:".to_string() } else { format!("plants[copy {}]:", k + 1) };
    let mut out = CopyRun { stop: None, aborted: false, plants: Vec::new(), failed: false };
    let stop = |mut out: CopyRun, code: u8| {
        abort.store(true, Ordering::SeqCst);
        out.stop = Some(code);
        out
    };
    let step = |what: &str, r: Result<(), String>| r.map_err(|e| eprintln!("{pre} {what} failed: {e}"));
    if step("mkdir", fs::create_dir(&logs).map_err(|e| e.to_string())).is_err() {
        return stop(out, EXIT_SURVIVED);
    }
    // PLANTS-COPY-RESET-OUTPUTS: the tree before the copy is made: a tree file whose state differs later is not what
    // the copy was made from.
    let tree = match reset::tree(&cfg.src) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("{pre} recording the tree failed: {e}");
            return stop(out, EXIT_SURVIVED);
        }
    };
    // PLANTS-WARM-COPY: this copy's warm copy when it is free and syncs, held (locked) until the copy's work ends;
    // otherwise a cold copy in `--dir`, as without one.
    let mut warm: Option<Warm> = None;
    if let Some(root) = &cfg.warm {
        // A taken copy is used only when the host's warm copies with it fit their budget.
        let taken = take_warm(root, k).and_then(|w| w.map(|w| fit_budget(root, &w).map(|f| (w, f))).transpose());
        let gone = |f: &Fitted| f.evicted.iter().map(|(p, b)| format!("{} ({})", p.display(), gib(*b))).collect::<Vec<_>>().join(", ");
        match taken {
            Ok(Some((w, f))) if !f.fits => println!("{pre} warm copy {} does not fit the warm copies' budget ({}; removed, least recently used first: {}): a cold copy instead", w.path.display(), f.summary, gone(&f)),
            Ok(Some((w, f))) => {
                if !f.evicted.is_empty() {
                    println!("{pre} warm copies' budget {}; removed, least recently used first: {}", f.summary, gone(&f));
                }
                let start = Instant::now();
                match sync_warm(&cfg.src, &w.path) {
                    Ok(s) => {
                        println!("{pre} warm copy {} -> {} (synced by content in {:.1}s: {} files written with a fresh mtime, {} paths deleted; target directories pruned to cargo's cache, {} entries removed)", cfg.src.display(), w.path.display(), start.elapsed().as_secs_f64(), s.written, s.deleted, s.pruned);
                        warm = Some(w);
                    }
                    Err(e) => println!("{pre} warm copy {} not used ({e}); a cold copy instead", w.path.display()),
                }
            }
            Ok(None) => println!("{pre} warm copy {}/copy-{} is busy (another run holds its lock); a cold copy instead", root.display(), k + 1),
            Err(e) => println!("{pre} warm copy in {} not used ({e}); a cold copy instead", root.display()),
        }
    }
    let copy = warm.as_ref().map_or_else(|| cold.clone(), |w| w.path.clone());
    let tag = if warm.is_some() { warm_build_tag() } else { run_build_tag() };
    println!("{pre} build tag {tag} ({})", if warm.is_some() { "this warm copy's, the same every run" } else { "this run's" });
    if warm.is_none() {
        // The source only: `target/` holds deliberately unreadable test files and stale builds.
        let mut rsync = Command::new("rsync");
        rsync.arg("-a").args(COPY_EXCLUDES).arg(format!("{}/", cfg.src.display())).arg(&copy);
        if step("copy", crate::run(&mut rsync)).is_err() {
            return stop(out, EXIT_SURVIVED);
        }
        println!("{pre} copy {} -> {}", cfg.src.display(), copy.display());
    }
    match source_paths(&cfg.src) {
        Ok((paths, how)) => {
            let missing = missing_in(&copy, &paths);
            if !missing.is_empty() {
                let shown: Vec<&str> = missing.iter().take(20).map(String::as_str).collect();
                eprintln!("{pre} REFUSED: the copy lacks {} of {} source paths ({how}), so a test could miss a file it needs: {}{}", missing.len(), paths.len(), shown.join(", "), if missing.len() > 20 { ", ..." } else { "" });
                return stop(out, EXIT_REFUSED);
            }
            println!("{pre} copy check: all {} source paths ({how}) are in the copy", paths.len());
        }
        Err(e) => {
            eprintln!("{pre} REFUSED: cannot list the source paths of {}: {e}", cfg.src.display());
            return stop(out, EXIT_REFUSED);
        }
    }
    // PLANTS-SKIP-NOT-CAUGHT: the test caches the tree's tests made, so the copy's tests find them (a skip is not a catch).
    match copies::carry_test_caches(&cfg.src, &copy) {
        Ok(n) if n.is_empty() => println!("{pre} test caches: the tree has no target/{}* (the tests compile what they need)", copies::CARRIED_PREFIX),
        Ok(n) => println!("{pre} test caches carried from the tree: target/{}", n.join(", target/")),
        Err(e) => println!("{pre} test caches not carried ({e}); the tests compile what they need"),
    }
    // PLANTS-COPY-RESET-OUTPUTS: the moment the copy equals the tree; a copy file written after it is stashed by each
    // plant's snapshot ([`reset::snapshot`]).
    let marks = match reset::mark(&logs.join(".copy-ready")) {
        Ok(ready) => reset::Marks { tree, ready },
        Err(e) => {
            eprintln!("{pre} mark failed: {e}");
            return stop(out, EXIT_SURVIVED);
        }
    };
    let plants: Vec<&Plant> = share.iter().map(|&i| &cfg.plants[i]).collect();
    // PLANTS-UNGROUPED-MUTANTS: a plant's products are built ungrouped (a compile only: a mutant's behaviour does not
    // depend on the start-up layout) unless the plant measures the layout ([`targets_layout`] or `layout:traced`).
    use crate::hotlists::Layout;
    // This copy's plants, owned: the products check and a failed baseline's message take a slice of them.
    let owned: Vec<Plant> = plants.iter().map(|p| (*p).clone()).collect();
    let layouts: Vec<Layout> = share.iter().map(|&i| if traced[i] { Layout::Traced } else { Layout::Ungrouped }).collect();
    // The products, then each distinct command on the unmutated copy, once per layout the plants use: each command's
    // baseline sees the products in the layout its plants are built with. SO-MUTANT-PRODUCTS: the first plant's
    // layout last, so the copy holds it when the plants start (a partial rebuild needs the ungrouped full set there,
    // and a plant that only reads the products needs no restore build).
    let mut baseline: Vec<(String, Vec<String>, Layout)> = Vec::new();
    let mut n = 0;
    let order = if layouts.first() == Some(&Layout::Traced) { [Layout::Ungrouped, Layout::Traced] } else { [Layout::Traced, Layout::Ungrouped] };
    for layout in order {
        if !layouts.contains(&layout) {
            continue;
        }
        let so = if layout == Layout::Traced && layouts.contains(&Layout::Ungrouped) { "so-traced" } else { "so" };
        // PLANTS-PRODUCTS-ONCE: built only when a plant of this layout here reads them.
        if share.iter().zip(&layouts).any(|(&i, l)| *l == layout && needs[i].reads) {
            baseline.push((so.into(), cfg.prepare.clone(), layout));
        }
        let start = baseline.len();
        for (p, _) in plants.iter().zip(&layouts).filter(|(_, l)| **l == layout) {
            if !baseline[start..].iter().any(|(_, argv, _)| argv[2] == p.cmd) {
                n += 1;
                baseline.push((format!("baseline-{n}"), sh(&p.cmd), layout));
            }
        }
    }
    // The layout the products in the copy hold (the last build's).
    let mut held = Layout::Ungrouped;
    // XTASK-PLANT-BUILD-OPT: (command, layout, the command run instead) of the commands whose plants build xtask's
    // tests unoptimised.
    let mut unoptimised: Vec<(String, Layout, String)> = Vec::new();
    for (name, argv, layout) in &baseline {
        if abort.load(Ordering::SeqCst) {
            out.aborted = true;
            return out;
        }
        let log = logs.join(format!("{name}.log"));
        // A product build has its own limit.
        let build = name.starts_with("so");
        let limit = if build { cfg.prepare_timeout } else { cfg.timeout };
        let start = Instant::now();
        // PLANTS-ONE-BASELINE: another copy builds these baseline products for this one; restore its set.
        if let Some(p) = build.then(|| shared.provider_for(k, *layout)).flatten() {
            let Some(slot) = shared.wait(*layout, abort) else {
                out.aborted = true;
                return out;
            };
            let waited = start.elapsed().as_secs_f64();
            let why = match slot {
                Slot::Ready(t) if t == tag => {
                    let restoring = Instant::now();
                    match (cfg.restore)(&shared.dir, Baselines::name(*layout), &copy) {
                        Ok(n) => {
                            held = *layout;
                            let line = format!("{pre} baseline products: restored from copy {} ({name}: {n} products, layout {}, build tag {tag}, every file checked by sha256; waited {waited:.0}s, restored in {:.1}s)", p + 1, layout_name(*layout), restoring.elapsed().as_secs_f64());
                            let _ = fs::write(&log, format!("{line}\n"));
                            println!("{line}");
                            continue;
                        }
                        Err(e) => format!("the restore failed: {e}"),
                    }
                }
                Slot::Ready(t) => format!("copy {} built them with build tag {t}, this copy's is {tag}", p + 1),
                Slot::Gone(e) => e,
                Slot::Pending => "still pending".into(),
            };
            println!("{pre} baseline products: not restored from copy {} ({why}); built here", p + 1);
        }
        // XTASK-PLANT-BUILD-OPT: a command that builds xtask's tests is first tried unoptimised; kept when its
        // baseline passes with short tests, else (any failure too) the baseline and its plants run it as written.
        if let Some(fast) = xtask_unoptimised(&argv[2]).filter(|_| !build) {
            let fast_log = logs.join(format!("{name}-unoptimised.log"));
            let fast_limit = limit.min(XTASK_UNOPT_BASELINE_SECS);
            let kept = run_logged(&copy, &sh(&fast), &fast_log, fast_limit, *layout, &tag).and_then(|end| keeps_unoptimised(end, &fs::read_to_string(&fast_log).unwrap_or_default()));
            match kept {
                Ok(secs) => {
                    println!("{pre} {name} ok ({fast}; layout {}; xtask's tests unoptimised (D-X.212): tests {secs:.1} s, in {:.0}s)", layout_name(*layout), start.elapsed().as_secs_f64());
                    unoptimised.push((argv[2].clone(), *layout, fast));
                    continue;
                }
                Err(why) => println!("{pre} {name}: xtask's tests unoptimised not kept ({why}; limit {fast_limit} s; log {}); run as written", fast_log.display()),
            }
        }
        match run_logged(&copy, argv, &log, limit, *layout, &tag) {
            Ok(End::Exited(0)) if build => {
                held = *layout;
                println!("{pre} {name} ok ({}; layout {}, NIJI_LAYOUT_TRACE={}, in {:.0}s)", argv.join(" "), layout_name(*layout), layout_env(*layout), start.elapsed().as_secs_f64());
                if shared.provides(k, *layout) {
                    let keeping = Instant::now();
                    match fs::create_dir_all(&shared.dir).map_err(|e| e.to_string()).and_then(|()| (cfg.snapshot)(&shared.dir, Baselines::name(*layout), &copy)) {
                        Ok(n) => {
                            println!("{pre} baseline products: kept for the other copies ({n} products, layout {}, build tag {tag}, in {:.1}s)", layout_name(*layout), keeping.elapsed().as_secs_f64());
                            shared.set(*layout, Slot::Ready(tag.clone()));
                        }
                        Err(e) => {
                            println!("{pre} baseline products: not kept for the other copies ({e}); each builds its own");
                            shared.set(*layout, Slot::Gone(format!("copy {} could not keep them: {e}", k + 1)));
                        }
                    }
                }
            }
            Ok(End::Exited(0)) => println!("{pre} {name} ok ({}; layout {})", argv.join(" "), layout_name(*layout)),
            Ok(End::Limit) if build => {
                println!("{pre} BASELINE FAILED: {name} timed out after {limit} s (prepare timeout; --prepare-timeout <secs>); no plant was applied. Last lines of {}:\n{}", log.display(), tail(&log, 20));
                return stop(out, EXIT_BASELINE);
            }
            Ok(rc) => {
                let hint = if *layout == Layout::Ungrouped && !build && rc != End::Limit { " (built ungrouped; a command that measures the start-up layout needs `layout:traced` on its plants, docs/plants.md)" } else { "" };
                // The plants whose command this baseline is: a failed baseline names them, not only `baseline-N`.
                let of = baseline_plants(&owned, &layouts, *layout, argv, build);
                let how = ended(rc, limit, if build { "--prepare-timeout" } else { "--timeout" });
                println!("{pre} BASELINE FAILED: {name} {how} ({}; layout {}; the command of plant(s) {}){hint}; no plant was applied. Last lines of {}:\n{}", argv.join(" "), layout_name(*layout), of.join(", "), log.display(), tail(&log, 20));
                return stop(out, EXIT_BASELINE);
            }
            Err(e) => {
                println!("{pre} BASELINE FAILED: {name}: {e}");
                return stop(out, EXIT_BASELINE);
            }
        }
    }
    // XTASK-PLANTS-PRODUCTS-REBUILD: a command that uses the products gets them rebuilt with the
    // mutant; the others reuse the baseline build, rebuilt unmutated first if a plant left a mutant in it.
    // PLANTS-PRODUCTS-ONCE: a plant that may change the products and whose command uses them gets them rebuilt with its
    // mutant ([`Need::mutant`]); one that only reads them runs on the unmutated build in its layout (rebuilt so first
    // when a plant left its mutant or another layout in it); one that reads none needs nothing.
    let mut products_hold_mutant = false;
    // SO-MUTANT-PRODUCTS: whether target/niji holds the unmutated ungrouped full set, which a partial rebuild keeps
    // (a reset that lost files outside it, such as rewritten dep-info files, leaves it so).
    let mut niji_clean = held == Layout::Ungrouped;
    for ((&i, p), &layout) in share.iter().zip(&plants).zip(&layouts) {
        if abort.load(Ordering::SeqCst) {
            out.aborted = true;
            return out;
        }
        let plant_start = Instant::now();
        let need = needs[i];
        let products = need.mutant;
        let mut build = if need.reads { format!("the baseline products (layout {}), not rebuilt", layout_name(held)) } else { "none (its command reads no products)".to_string() };
        // A command that reads no products needs none here, as in a copy that builds none ([`assign`]).
        let restore = need.reads && !products && (products_hold_mutant || held != layout);
        let restore_layout = layout;
        if restore {
            let log = logs.join(format!("{}.so-restore.log", p.id));
            let start = Instant::now();
            match run_logged(&copy, &cfg.prepare, &log, cfg.prepare_timeout, restore_layout, &tag) {
                Ok(End::Exited(0)) => {
                    products_hold_mutant = false;
                    niji_clean = restore_layout == Layout::Ungrouped;
                    held = restore_layout;
                    build = format!("the products, rebuilt unmutated after the last plant, layout {}, in {:.0}s (log {})", layout_name(restore_layout), start.elapsed().as_secs_f64(), log.display());
                }
                rc => {
                    let how = match rc { Ok(rc) => ended(rc, cfg.prepare_timeout, "--prepare-timeout"), Err(e) => e };
                    println!("{pre} {}: ERROR: rebuilding the unmutated products ({}): {how}; stopping (log {})", p.id, cfg.prepare.join(" "), log.display());
                    return stop(out, EXIT_SURVIVED);
                }
            }
        }
        let error = |out: &mut CopyRun, e: String| {
            println!("{pre} {}: ERROR: {e}", p.id);
            out.plants.push((i, None, format!("# {}: ERROR: {e}", p.id)));
            out.failed = true;
        };
        let file = copy.join(&p.path);
        let original = match fs::read_to_string(&file) {
            Ok(s) => s,
            Err(e) => {
                error(&mut out, format!("cannot read {}: {e}", p.path));
                continue;
            }
        };
        let mutant = match mutate(&original, &p.pattern) {
            Ok(m) => m,
            Err(e) => {
                error(&mut out, e);
                continue;
            }
        };
        // PLANTS-COPY-RESET-OUTPUTS: the copy as this plant finds it, put back after it (every file its build and
        // command wrote, not only the planted one), so the next plant's verdict is the one it gets alone.
        let snap_start = Instant::now();
        let snap = match reset::snapshot(&copy, &marks) {
            Ok(s) => s,
            Err(e) => {
                println!("{pre} {}: ERROR: recording the copy before the plant: {e}; stopping", p.id);
                return stop(out, EXIT_SURVIVED);
            }
        };
        let snap_secs = snap_start.elapsed().as_secs_f64();
        let (pre_hold, pre_held, pre_clean) = (products_hold_mutant, held, niji_clean);
        if let Err(e) = write_fresh(&file, &mutant) {
            error(&mut out, e);
            if let Err(e) = reset::reset(&copy, &cfg.src, &snap, &marks) {
                println!("{pre} {}: ERROR: resetting the copy: {e}; stopping", p.id);
                return stop(out, EXIT_SURVIVED);
            }
            continue;
        }
        let mut log = logs.join(format!("{}.log", p.id));
        let mut built = Ok(End::Exited(0));
        // SO-MUTANT-PRODUCTS: only the groups the command reads, on the unmutated full set of this layout.
        let only = narrow.get(i).cloned().flatten().filter(|_| products && niji_clean && layout == Layout::Ungrouped);
        if products {
            let so_log = logs.join(format!("{}.so.log", p.id));
            let start = Instant::now();
            let mut argv = cfg.prepare.clone();
            argv.extend(only.iter().flat_map(|s| ["--products".to_string(), s.clone()]));
            built = run_logged(&copy, &argv, &so_log, cfg.prepare_timeout, layout, &tag);
            held = layout;
            let what = only.as_ref().map_or(String::new(), |s| format!(" (only {s}; the other products the baseline's)"));
            build = format!("the products, rebuilt with the mutant{what}, layout {}, in {:.0}s (log {})", layout_name(layout), start.elapsed().as_secs_f64(), so_log.display());
            if !matches!(built, Ok(End::Exited(0))) {
                // The mutant does not build: judged on the build's log, the command is not run.
                build = format!("the products build failed on the mutant: {build}");
                log = so_log;
            }
        }
        let mut build_timed_out = products && matches!(built, Ok(End::Limit));
        // XTASK-PLANT-BUILD-OPT: the command as its baseline kept it (unoptimised xtask tests, D-X.212) or as written.
        let cmd = unoptimised.iter().find(|(c, l, _)| *c == p.cmd && *l == layout).map_or(p.cmd.as_str(), |(_, _, fast)| fast.as_str());
        let rc = if matches!(built, Ok(End::Exited(0))) { run_watched(&copy, &logs, &p.id, cmd, only.is_some() && products, &log, cfg.timeout, layout, &tag) } else { Ok((built, None)) };
        // SO-MUTANT-PRODUCTS: a command that read a product the partial build left (or ran unwatched) is not judged
        // on it: the products are rebuilt in full with the mutant and the command runs again.
        let rc = match rc {
            Ok((rc, Some(why))) => {
                let so_log = logs.join(format!("{}.so-full.log", p.id));
                let start = Instant::now();
                let full = run_logged(&copy, &cfg.prepare, &so_log, cfg.prepare_timeout, layout, &tag);
                build = format!("{build}; its command ({}) {why}: the products rebuilt in full with the mutant in {:.0}s (log {}) and the command run again", rc_text(&rc), start.elapsed().as_secs_f64(), so_log.display());
                build_timed_out = matches!(full, Ok(End::Limit));
                if matches!(full, Ok(End::Exited(0))) {
                    run_logged(&copy, &sh(cmd), &log, cfg.timeout, layout, &tag)
                } else {
                    build = format!("the products build failed on the mutant: {build}");
                    log = so_log;
                    full
                }
            }
            Ok((rc, None)) => rc,
            Err(e) => Err(e),
        };
        // Restore by writing (a fresh mtime) before anything else can go wrong.
        if let Err(e) = write_fresh(&file, &original) {
            println!("{pre} {}: ERROR: restore: {e}; stopping (the copy holds the mutant)", p.id);
            return stop(out, EXIT_SURVIVED);
        }
        let reset_start = Instant::now();
        match reset::reset(&copy, &cfg.src, &snap, &marks) {
            Ok(r) => {
                let (paths, links, _) = snap.counts();
                let products_note = if r.lost.is_empty() {
                    // Every file of the target area is back as it was: so are the products.
                    products_hold_mutant = pre_hold;
                    niji_clean = pre_clean;
                    held = pre_held;
                    String::new()
                } else {
                    products_hold_mutant = true;
                    niji_clean = pre_clean && !r.lost.iter().any(|p| p.starts_with("target/niji/"));
                    let shown: Vec<&str> = r.lost.iter().take(5).map(String::as_str).collect();
                    format!(" ({}{}; the products are rebuilt before the next plant that reads them)", shown.join(", "), if r.lost.len() > 5 { ", ..." } else { "" })
                };
                println!(
                    "{pre} {}: copy reset to its pre-plant state (recorded {paths} paths, {links} hard links, in {snap_secs:.2}s; reset in {:.2}s: {} source paths restored, {} target paths put back, {} added paths removed, {} rewritten in place removed{products_note})",
                    p.id,
                    reset_start.elapsed().as_secs_f64(),
                    r.restored,
                    r.relinked,
                    r.removed,
                    r.lost.len()
                );
            }
            Err(e) => {
                println!("{pre} {}: ERROR: resetting the copy after the plant: {e}; stopping (the copy may hold the plant's outputs)", p.id);
                return stop(out, EXIT_SURVIVED);
            }
        }
        let rc = match rc {
            Ok(rc) => rc,
            Err(e) => {
                error(&mut out, e);
                continue;
            }
        };
        let (verdict, detail) = match (&p.expect, rc) {
            _ if build_timed_out => (Verdict::BuildTimeout, format!("the products build timed out after {} s (prepare timeout); the mutant was not tested", cfg.prepare_timeout)),
            (Expect::Equivalent(why), End::Exited(0)) => (Verdict::Equivalent, why.clone()),
            (_, End::Exited(0)) => (Verdict::Survived, format!("`{}` passed on the mutant", p.cmd)),
            (_, End::Limit) => (Verdict::CaughtTimeout, past_limit(&p.cmd, cfg.timeout)),
            (Expect::Msg(re), End::Exited(rc)) if log_matches(&log, re) => (Verdict::Caught, format!("rc {rc}, /{re}/ in the log")),
            (Expect::Msg(re), End::Exited(rc)) => (Verdict::WarnNoMsg, format!("rc {rc}, but /{re}/ is not in {}", log.display())),
            (Expect::Equivalent(_), End::Exited(rc)) => (Verdict::Caught, format!("rc {rc} (declared equivalent, but caught)")),
            (Expect::RcOnly, End::Exited(rc)) => (Verdict::WarnRcOnly, format!("rc {rc}, no msg: given")),
        };
        // XTASK-PLANTS-CATCHER: a failed command names what failed, kept beside the plants in results.txt.
        let text = String::from_utf8_lossy(&fs::read(&log).unwrap_or_default()).into_owned();
        let by = match rc {
            _ if build_timed_out => None,
            End::Exited(0) => None,
            End::Limit => Some(format!("timeout: {}", past_limit(&p.cmd, cfg.timeout))),
            End::Exited(_) => Some(catcher(&text)),
        };
        // PLANTS-SKIP-NOT-CAUGHT: a test that skipped under the mutant did not test it.
        let skipped = skips::skips(&text);
        let msg_ran = match &p.expect {
            Expect::Msg(re) if verdict == Verdict::Caught && !skipped.is_empty() => exec::text_matches(&skips::without_skips(&text), re),
            _ => false,
        };
        let (verdict, detail) = skips::judge(verdict, detail, by.as_deref(), msg_ran, &skipped, &p.skips);
        println!("{pre} {}: {} ({}; log {}; build: {build}; plant in {:.0}s)", p.id, verdict.label(), detail, log.display(), plant_start.elapsed().as_secs_f64());
        for s in &skipped {
            println!("{pre} {}: skipped under the mutant: {}: {}", p.id, s.set, s.reason);
        }
        let skip_note = if skipped.is_empty() { String::new() } else { format!("; skipped under the mutant: {}", skips::named(&skipped)) };
        let line = match &by {
            Some(by) if !matches!(verdict, Verdict::Survived | Verdict::WarnSkip) => {
                println!("{pre} {}: caught by {by}", p.id);
                format!("# {}: {}, caught by {by}{skip_note}", p.id, verdict.label())
            }
            _ => format!("# {}: {}{skip_note}", p.id, verdict.label()),
        };
        out.plants.push((i, Some(verdict), line));
    }
    out
}

/// `Ok(rc)` or the error, for a log line.
fn rc_text(rc: &Result<End, String>) -> String {
    match rc {
        Ok(End::Exited(rc)) => format!("rc {rc}"),
        Ok(End::Limit) => "timed out".into(),
        Err(e) => e.clone(),
    }
}

/// SO-MUTANT-PRODUCTS: plant `id`'s command `cmd` in `copy`, watched (when `watch`) for opens below `target/niji`; with
/// its result, why it must run again on a full rebuild: it read products the partial build left, or the watch failed.
#[allow(clippy::too_many_arguments)]
fn run_watched(copy: &Path, logs: &Path, id: &str, cmd: &str, watch: bool, log: &Path, timeout: u64, layout: crate::hotlists::Layout, tag: &str) -> Result<(Result<End, String>, Option<String>), String> {
    if !watch {
        return Ok((run_logged(copy, &sh(cmd), log, timeout, layout, tag), None));
    }
    let mut reads = match crate::so_cache::Reads::start_on(copy, &copy.join("target/niji"), &logs.join(format!("{id}.reads"))) {
        Ok(r) => r,
        Err(e) => return Ok((Err(format!("not run: no read watcher ({e})")), Some("could not be watched".into()))),
    };
    let rc = run_logged(copy, &sh(cmd), log, timeout, layout, tag);
    let why = match reads.so_far().and_then(|r| stale_reads(copy, &r)) {
        Ok(stale) if stale.is_empty() => None,
        Ok(stale) => Some(format!("read {} product(s) left from the baseline ({}{})", stale.len(), stale.iter().take(5).cloned().collect::<Vec<_>>().join(", "), if stale.len() > 5 { ", ..." } else { "" })),
        Err(e) => Some(format!("ran with its reads unknown ({e})")),
    };
    Ok((rc, why))
}
