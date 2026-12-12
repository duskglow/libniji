//! `cargo xtask mutants --dir <new-dir> [--base <ref>] [--diff <file>] [--shard <k>/<n>] [--timeout <secs>]
//! [--warm <dir>|--cold] [--list]`: cargo-mutants on the branch's diff of Rust library and xtask sources, a survivors
//! report beside the plants (`docs/plants.md`, "Generated mutants"; D-X record of this command).
//!
//! The diff is `--diff <file>` (a unified diff; a synced role has no git history), else `git diff` of the work tree
//! against its merge base with `--base` (default `origin/next`). Only the sections of `crates/<c>/src/**.rs` and
//! `xtask/src/**.rs` files that exist and are not generated are kept ([`keep_path`]); every other section is named
//! with why it is dropped. Per crate holding kept files, `cargo mutants --in-diff` runs with the tests the direct tier
//! of `cargo xtask affected` selects for those files, less those that read the products
//! ([`crate::affected::mutant_tests`]), `--timeout` (default 600 s, the plants' limit) and `--in-place` in a copy
//! made as the plants make theirs (`plants/copies.rs`: the role's warm copy when free, else a cold copy in `--dir`).
//!
//! The MISSED and TIMEOUT mutants are written to `<dir>/survivors.txt`, one per line with file:line and operator,
//! for the author to answer in the hand-back (a new test, a plant, or `equivalent:<reason>`). Survivors are advice,
//! never a red: the command exits 0 when every crate ran, 2 when a baseline or cargo-mutants itself failed, 3 when
//! the input is refused. `--list` only counts the mutants per crate (no copy, no build).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::time::Instant;

/// The cargo-mutants release this command is written for (docs/toolchain.md); another is refused, since the outcome
/// files and the mutation operators it reads are that release's.
pub const PINNED: &str = "27.1.0";

/// The per-mutant test limit in seconds: the plants' (`plants::DEFAULT_TIMEOUT`, owner 11-05).
const DEFAULT_TIMEOUT: u64 = 600;

/// The limit for one build of a mutant: a hang guard, as the plants' `--prepare-timeout`.
const BUILD_TIMEOUT: u64 = 3600;

const EXIT_FAILED: u8 = 2;
const EXIT_REFUSED: u8 = 3;

const USAGE: &str = "usage: cargo xtask mutants --dir <new-dir> [--base <ref>] [--diff <file>] [--shard <k>/<n>] [--timeout <secs>] [--warm <dir>|--cold] [--list]";

#[derive(Debug, PartialEq)]
struct Config {
    dir: PathBuf,
    base: String,
    diff: Option<PathBuf>,
    shard: Option<(u32, u32)>,
    timeout: u64,
    /// `None`: `--cold`; `Some(None)`: the default warm copies ([`crate::plants::default_warm`]).
    warm: Option<Option<PathBuf>>,
    list: bool,
}

fn parse_args(args: &[String]) -> Result<Config, String> {
    let mut cfg = Config { dir: PathBuf::new(), base: "origin/next".into(), diff: None, shard: None, timeout: DEFAULT_TIMEOUT, warm: Some(None), list: false };
    let mut dir = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut value = |what: &str| it.next().cloned().ok_or_else(|| format!("{a} needs {what}"));
        match a.as_str() {
            "--dir" => dir = Some(PathBuf::from(value("a directory")?)),
            "--base" => cfg.base = value("a ref")?,
            "--diff" => cfg.diff = Some(PathBuf::from(value("a file")?)),
            "--shard" => cfg.shard = Some(parse_shard(&value("<k>/<n>")?)?),
            "--timeout" => cfg.timeout = value("seconds")?.parse().ok().filter(|t| *t > 0).ok_or("--timeout needs a positive number of seconds")?,
            "--warm" => cfg.warm = Some(Some(PathBuf::from(value("a directory")?))),
            "--cold" => cfg.warm = None,
            "--list" => cfg.list = true,
            _ => return Err(format!("unexpected argument {a}")),
        }
    }
    cfg.dir = dir.ok_or("--dir <new-dir> is required")?;
    Ok(cfg)
}

/// `k/n` with `k < n` (cargo-mutants numbers shards from 0).
fn parse_shard(s: &str) -> Result<(u32, u32), String> {
    let (k, n) = s.split_once('/').ok_or("--shard is <k>/<n>")?;
    match (k.parse::<u32>(), n.parse::<u32>()) {
        (Ok(k), Ok(n)) if k < n => Ok((k, n)),
        _ => Err(format!("--shard {s}: <k>/<n> with 0 <= k < n")),
    }
}

/// One file's section of a unified diff: the path on the new side and the section's text.
#[derive(Debug, PartialEq)]
struct Section {
    path: String,
    text: String,
}

/// The sections of `diff`, one per `diff --git` header; a deleted file (new side `/dev/null`) has no new code and no
/// section.
fn split_diff(diff: &str) -> Vec<Section> {
    let mut out: Vec<Section> = Vec::new();
    let mut deleted = false;
    for line in diff.split_inclusive('\n') {
        if let Some(rest) = line.strip_prefix("diff --git ") {
            if deleted {
                out.pop();
            }
            deleted = false;
            let path = rest.trim_end().rsplit_once(" b/").map_or("", |(_, b)| b).to_string();
            out.push(Section { path, text: String::new() });
        } else if line.trim_end() == "+++ /dev/null" {
            deleted = true;
        } else if let (Some(p), Some(s)) = (line.strip_prefix("+++ b/"), out.last_mut()) {
            s.path = p.trim_end().to_string();
        }
        if let Some(s) = out.last_mut() {
            s.text.push_str(line);
        }
    }
    if deleted {
        out.pop();
    }
    out
}

/// Why the diff of `path` is not mutated (`None`: it is). `text` is the file in the tree (`None`: absent). Only the
/// Rust sources of a crate's library or binaries and of xtask: no C or assembly (csys), no tests, benches or build
/// scripts, no generated file (cargo-mutants would mutate a generator's output, not its source).
fn keep_path(path: &str, text: Option<&str>) -> Option<&'static str> {
    let rust_src = path.ends_with(".rs") && (path.starts_with("xtask/src/") || path.strip_prefix("crates/").and_then(|r| r.split_once('/')).is_some_and(|(_, r)| r.starts_with("src/")));
    if !rust_src {
        return Some("not a Rust source under crates/<crate>/src/ or xtask/src/");
    }
    match text {
        None => Some("not in the tree"),
        Some(t) if crate::health::is_generated(t) => Some("a generated file"),
        Some(_) => None,
    }
}

/// One mutant of an outcome file: `<file>:<line>:<col>: <operator and place>`.
#[derive(Debug, PartialEq, Clone)]
struct Mutant {
    file: String,
    line: u32,
    what: String,
}

fn parse_mutant(l: &str) -> Option<Mutant> {
    let (file, rest) = l.split_once(".rs:")?;
    let (line, rest) = rest.split_once(':')?;
    let (_col, what) = rest.split_once(": ")?;
    Some(Mutant { file: format!("{file}.rs"), line: line.parse().ok()?, what: what.trim().to_string() })
}

/// The outcomes of one crate's run, from cargo-mutants' `mutants.out/<outcome>.txt` files.
#[derive(Debug, Default, PartialEq)]
struct Outcomes {
    caught: Vec<Mutant>,
    missed: Vec<Mutant>,
    timeout: Vec<Mutant>,
    unviable: Vec<Mutant>,
}

fn read_outcomes(out: &Path) -> Outcomes {
    let read = |name: &str| fs::read_to_string(out.join(format!("{name}.txt"))).unwrap_or_default().lines().filter_map(parse_mutant).collect();
    Outcomes { caught: read("caught"), missed: read("missed"), timeout: read("timeout"), unviable: read("unviable") }
}

/// The survivors report: a count line per crate, then each MISSED and TIMEOUT mutant on its own line with a blank
/// answer for the hand-back.
fn report(runs: &[(String, Outcomes)]) -> String {
    let mut s = String::from("# cargo xtask mutants: survivors (advice, not a gate). Answer each line in the hand-back: a new test, a plant, or equivalent:<reason>.\n");
    for (krate, o) in runs {
        s.push_str(&format!("# {krate}: {} caught, {} missed, {} timeout, {} unviable\n", o.caught.len(), o.missed.len(), o.timeout.len(), o.unviable.len()));
    }
    for (_, o) in runs {
        for (kind, list) in [("MISSED", &o.missed), ("TIMEOUT", &o.timeout)] {
            for m in list {
                s.push_str(&format!("{kind} {}:{} {} | answer:\n", m.file, m.line, m.what));
            }
        }
    }
    s
}

/// The `cargo mutants` arguments for one crate.
fn mutants_args(cfg: &Config, t: &crate::affected::MutantTests, diff: &Path, out: &Path) -> Vec<String> {
    let mut a: Vec<String> = ["mutants", "--no-config", "--in-diff"].map(String::from).to_vec();
    a.push(diff.display().to_string());
    a.extend(["--package".into(), t.krate.clone()]);
    if cfg.list {
        a.push("--list".into());
        return a;
    }
    a.extend(["--in-place".into(), "--timeout".into(), cfg.timeout.to_string(), "--build-timeout".into(), BUILD_TIMEOUT.to_string()]);
    a.extend(["--output".into(), out.display().to_string()]);
    if let Some((k, n)) = cfg.shard {
        a.extend(["--shard".into(), format!("{k}/{n}")]);
    }
    for p in &t.packages {
        a.extend(["--test-package".into(), p.clone()]);
    }
    a.push("--".into());
    a.extend(t.args.iter().cloned());
    a
}

fn git(root: &Path, args: &[&str]) -> Result<String, String> {
    let out = Command::new("git").current_dir(root).args(args).stdin(Stdio::null()).output().map_err(|e| format!("git: {e}"))?;
    if !out.status.success() {
        return Err(format!("git {}: {}", args.join(" "), String::from_utf8_lossy(&out.stderr).trim()));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn the_diff(root: &Path, cfg: &Config) -> Result<String, String> {
    if let Some(f) = &cfg.diff {
        return fs::read_to_string(f).map_err(|e| format!("{}: {e}", f.display()));
    }
    if git(root, &["rev-parse", "--verify", "--quiet", "HEAD"]).is_err() {
        return Err("no git history here (a synced role): pass the branch's diff with --diff <file>".into());
    }
    let mb = git(root, &["merge-base", "HEAD", &cfg.base])?;
    git(root, &["diff", "--no-color", "--no-ext-diff", mb.trim()])
}

pub fn main(root: &Path, args: &[String]) -> ExitCode {
    match run(root, args) {
        Ok(()) => ExitCode::SUCCESS,
        Err((code, e)) => {
            eprintln!("mutants: {e}");
            if code == EXIT_REFUSED {
                eprintln!("{USAGE}");
            }
            ExitCode::from(code)
        }
    }
}

fn run(root: &Path, args: &[String]) -> Result<(), (u8, String)> {
    let refused = |e: String| (EXIT_REFUSED, e);
    let failed = |e: String| (EXIT_FAILED, e);
    let cfg = parse_args(args).map_err(refused)?;
    let version = Command::new("cargo").args(["mutants", "--version"]).stdin(Stdio::null()).output().map_err(|e| refused(format!("cargo mutants: {e}")))?;
    let version = String::from_utf8_lossy(&version.stdout).trim().to_string();
    if version != format!("cargo-mutants {PINNED}") {
        return Err(refused(format!("cargo-mutants {PINNED} is required (docs/toolchain.md), found `{version}`")));
    }
    if let Some(p) = cfg.dir.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(p).map_err(|e| refused(format!("{}: {e}", p.display())))?;
    }
    fs::create_dir(&cfg.dir).map_err(|e| refused(format!("--dir {} must be new: {e}", cfg.dir.display())))?;
    let dir = fs::canonicalize(&cfg.dir).map_err(|e| failed(e.to_string()))?;
    let diff = the_diff(root, &cfg).map_err(refused)?;
    let mut kept: Vec<Section> = Vec::new();
    for s in split_diff(&diff) {
        match keep_path(&s.path, fs::read_to_string(root.join(&s.path)).ok().as_deref()) {
            None => kept.push(s),
            Some(why) => println!("mutants: {} not mutated: {why}", s.path),
        }
    }
    let files: Vec<String> = kept.iter().map(|s| s.path.clone()).collect();
    let (plans, stray) = crate::affected::mutant_tests(root, &files);
    for f in &stray {
        println!("mutants: {f} not mutated: in no workspace crate");
    }
    let mut todo = Vec::new();
    for t in &plans {
        let d = dir.join(format!("{}.diff", t.krate));
        let text: String = kept.iter().filter(|s| t.files.contains(&s.path)).map(|s| s.text.as_str()).collect();
        fs::write(&d, text).map_err(|e| failed(format!("{}: {e}", d.display())))?;
        for why in &t.left_out {
            println!("mutants: {}: not run: {why}", t.krate);
        }
        if t.packages.is_empty() {
            println!("mutants: {}: not mutated: no test the direct tier selects for it runs without the products (the plants cover it)", t.krate);
            continue;
        }
        println!("mutants: {}: {} (tests: --test-package {} -- {})", t.krate, t.files.join(", "), t.packages.join(","), t.args.join(" "));
        todo.push((t, d));
    }
    if todo.is_empty() {
        println!("mutants: nothing to mutate");
        fs::write(dir.join("survivors.txt"), report(&[])).map_err(|e| failed(e.to_string()))?;
        return Ok(());
    }
    if cfg.list {
        for (t, d) in &todo {
            let out = Command::new("cargo").current_dir(root).args(mutants_args(&cfg, t, d, &dir)).stdin(Stdio::null()).output().map_err(|e| failed(format!("cargo mutants: {e}")))?;
            if !out.status.success() {
                return Err(failed(format!("cargo mutants --list for {}: {}", t.krate, String::from_utf8_lossy(&out.stderr).trim())));
            }
            println!("mutants: {}: {} mutants", t.krate, String::from_utf8_lossy(&out.stdout).lines().count());
        }
        return Ok(());
    }
    // The copy, as the plants make theirs: the warm copy of this shard's number when free, else a cold one in --dir.
    let k = cfg.shard.map_or(0, |(k, _)| k as usize);
    let warm_root = cfg.warm.as_ref().and_then(|w| w.clone().or_else(|| crate::plants::default_warm(&dir, root)));
    let warm = warm_root.as_ref().and_then(|r| crate::plants::take_synced_warm(root, r, k, "mutants:"));
    let copy = warm.as_ref().map_or_else(|| dir.join("src"), |w| w.path.clone());
    match crate::plants::fill_and_check(root, &copy, warm.is_none(), "mutants:") {
        Ok(()) => {}
        Err(crate::plants::CopyFailed::Copy(e)) => return Err(failed(format!("copy failed: {e}"))),
        Err(crate::plants::CopyFailed::Refused(e)) => return Err(refused(e)),
    }
    let mut runs = Vec::new();
    let mut bad = Vec::new();
    for (t, d) in &todo {
        let out = dir.join(&t.krate);
        let log = dir.join(format!("{}.log", t.krate));
        let args = mutants_args(&cfg, t, d, &out);
        println!("mutants: {}: cargo {} (log {})", t.krate, args.join(" "), log.display());
        let file = fs::File::create(&log).map_err(|e| failed(format!("{}: {e}", log.display())))?;
        let err = file.try_clone().map_err(|e| failed(e.to_string()))?;
        let start = Instant::now();
        let st = Command::new("cargo").current_dir(&copy).args(&args).stdin(Stdio::null()).stdout(file).stderr(err).status().map_err(|e| failed(format!("cargo mutants: {e}")))?;
        // cargo-mutants: 0 every mutant caught, 2 some missed, 3 some timed out; 4 the baseline failed.
        let code = st.code();
        println!("mutants: {}: ended in {:.0}s ({})", t.krate, start.elapsed().as_secs_f64(), code.map_or("killed by a signal".into(), |c| format!("exit {c}")));
        if !matches!(code, Some(0 | 2 | 3)) {
            bad.push(format!("{} ({}; see {})", t.krate, if code == Some(4) { "the baseline failed".to_string() } else { format!("{st}") }, log.display()));
        }
        runs.push((t.krate.clone(), read_outcomes(&out.join("mutants.out"))));
    }
    let text = report(&runs);
    let path = dir.join("survivors.txt");
    fs::write(&path, &text).map_err(|e| failed(format!("{}: {e}", path.display())))?;
    print!("{text}");
    println!("mutants: report {}", path.display());
    if !bad.is_empty() {
        return Err(failed(format!("cargo-mutants did not complete for {}", bad.join(", "))));
    }
    Ok(())
}

#[cfg(test)]
mod tests;
