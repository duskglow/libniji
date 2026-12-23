//! `cargo xtask precheck [--jobs <label>,...] [--head <sha>] [--only <check>,...] [--skip <check>,...] [--base <ref>] [--logs <dir>]
//! [--base-src <dir>] [--host <name>] [--story <id>]` (HANDBACK-INLOOP-CHECKS): every cheap check that judges a
//! hand-back, run in the agent's own loop on its role before it hands back. One verdict line per check
//! (`precheck: <check> ok|RED|WAIT|note ...`), each red naming its fix; exit 0 = green, 1 = a red, 3 = no red but a
//! named job is still queued or running (a hand-back now is `PENDING JOBS`, never `COMPLETE`), 2 = usage.
//!
//! Why: of 30 header-slice reds (11-14 to 11-18), 29 were decided by a check that ran only after the hand-back or was
//! never read: jobs still queued at a budget checkpoint, named jobs that failed later, jobs that tested older content
//! than the hand-back head, a FULL-tier `stubs` red, an undiagnosed gate, placeholder record ids. Each cost a whole new
//! run. The checks, in order (`--only` runs a subset, for a quick rerun; its verdict says it is partial. `--skip` leaves
//! checks out; a skip of `static` and `clippy` alone, which `ops handback-check` runs on the head merged with next,
//! says so and is still a hand-back precheck, any other skip is partial; XTASK-PRECHECK-SKIP-ASM-AFFECTED):
//!
//! 1. `stubs` and every other step of the FULL tier (`cargo xtask test`, `test_steps` in main.rs) that takes seconds:
//!    the policy audits, `trace`, `fuzz-check`, every `*-gen --check`, `remez --check`, `tables --check`
//!    ([`CHEAP_STEPS`], whatever the change touches), then the validation self-tests the FULL tier adds
//!    (`affected::VALIDATION_SELF_TESTS`). `stubs` writes into the tree: a file it rewrites is a red ("run
//!    `cargo xtask stubs` and commit"), since the committed tree is then not what the gate tests. Not here because
//!    they take minutes (times from a FULL gate on the Skylake-SP host, 11-18): `products` (424 s), the two nextest passes
//!    (1385 s and 875 s), `conformance` (27 s, needs the products), `native-examples` (54 s), `rust-dylib` (66 s).
//! 2. `static`: the rest of `cargo xtask static` (the list `~/bin/static-checks` and CI's precheck run), each check by
//!    name; the ones step 1 already ran are not run twice.
//!    `waste-counts` (PRECHECK-WASTE-CHECKS, `waste.rs`): the counted waste rows of `bench/waste/tailcost.c` on the
//!    products, only when the product cache holds this tree's set (then `cargo xtask so` is a copy; never a product
//!    build: without them a NOTE names the command that counts): a tail row whose T = 4000 minus T = 0 cost exceeds
//!    its limit, or a single-thread row with more locked operations, is red. A pass is stored by the products' and
//!    the program's hash.
//! 3. `placeholders`: the ops hand-back check's step b (`ops/handback.py` `id_problems`, which reuses CI's
//!    `CloneGit.placeholders`): a line the branch adds that names a placeholder id (`COMPAT-`, `D-` or `SR-` with `NEW` as its number) is red, except
//!    under `handoff/`, the placeholder machinery (`xtask/src/records/`, `tools/records_import.py`) and
//!    `records/pending/` (a pending record is the documented hand-back without an id: a note, `pending_notes`). Also
//!    red (rules/thread_common.txt, "Ids are assigned"): an added line of `docs/differences-from-glibc.md` (or a fragment of it, `docs/differences.d/`) or
//!    `docs/compat-flags.md` that names an id as pending or to-be-assigned. The fix names `ops reserve`. Not mirrored:
//!    the reservation check of a real id (`decision_id_problems`) needs the ops store; `ops handback-check` runs it.
//! 4. `train-owned`: the files of CI's train-owned rule (`ci.train_owned_changes`, also hand-back step b): a changed
//!    generated view (`path = "..."` in `records/views.toml`, `crates/math/KERNELS.md`, `docs/codemap/symbols.tsv`,
//!    `validation/code-health.tsv`) that differs from the merge base is a NOTE here, since the dispatcher restores it
//!    at hand-back (CI's rule itself stays red). The note names the file, the exact `git checkout <merge-base> --
//!    <file>` command and what to edit instead: a records view's records, fragments or prose, or for the other three
//!    files the code they are rendered from.
//!    `slice-contract` (plan/headers.md 4.1): a header slice story (`SL-HEADERS-*`, `--story` or the role's `.synced`)
//!    whose branch changes the shared header generator (`xtask/src/headers.rs`, `xtask/src/headers/*.rs` outside
//!    `slices/`, `spec/tools/header_check.py`) is red, with a `RULING NEEDED:` line naming the files. A file that an
//!    accepted ruling of the story's chain names (a row of `plan/headers-generator-rulings.tsv` on the merge base:
//!    the chain's first story id, matching it and its `-<n>` continuations, the file, the ruling) is a NOTE instead.
//!    `health` (CODE-HEALTH-RATCHET): `cargo xtask health --base <merge base>` as a verdict: a gated count that rises
//!    in an area, a function over a threshold that grows, a file over 2 000 code lines that appears or grows, a new
//!    shortcut pair or new calls to its rare side, and the per-site rules (an allow without a reason, an untagged tier
//!    function or memo static). Each line names the site and its fix; a row of `validation/code-health-accepted.tsv`
//!    accepts it. The base is the merge base (`git archive` in a checkout, the primed source in a role); without it
//!    only the per-site rules run, and that is a finding too. Notes until the switch of D-X.233, then red.
//! 5. `jobs` (`--jobs`, the labels you will name in `JOBS:`; labels of another host are left to `ops handback-check`):
//!    hand-back step a (`jobs_problems`): no job at all, or an ended job with rc != 0, is red (with the first failure
//!    lines of its log); a plants job must have run through `cargo xtask plants` (a `plants: copy` line); a job with a
//!    log but no `jobs.tsv` row is still queued or running: WAIT. A job is judged by its recorded kind (the `jobs.tsv`
//!    column) and tested record, never by the text of its label (a label is only a name). Also red: a `gate` job
//!    whose log has no `affected: ok` verdict (an `affected --list`, or a run that stopped before its verdict). Step
//!    a2 (`tested_problems`, the verifier's `dispatcher.tested_diff`): the job's `~/logs/.tested/<label>` content
//!    tree must be the tree the role holds now, outside prose (`handoff/`, `docs/`, `records/`, `results/`, `*.md`).
//!    A job that measures the merge base on purpose declares it in its kind, `baseline` (`jobrun <label> baseline --
//!    ...`): its content is not judged (a NOTE) when its tested record is a clean sync of exactly the merge base
//!    (`head` = `merge_base`), else it is red. Every other kind is judged on its content. See [`stale_files`] for how a
//!    role without git tells a prose-only difference.
//! 6. `head` (`--head <sha>`): the role holds that commit, synced from a clean worktree, so the jobs and checks above
//!    judged the head you hand back. In a git checkout a head that differs from HEAD only in prose ([`is_prose`], the
//!    verifier's tested rule through [`git_code_diff`]) is a NOTE. A role has no git and cannot see the hand-back
//!    head's content, so there any other head stays red; its line keeps the form `the role holds <40-hex> (synced
//!    <time>), not <sha>` for a caller with git to judge the pair by the same rule.
//! 7. `clippy`: `cargo xtask clippy` (the gate's flags), last because it is the slowest.
//! 8. `msrv` (D-X.185): the workspace's `rust-version`, an exact release, still builds the tree: [`msrv_verdict`].
//!
//! Changed files and added lines come from git in a checkout (merge base with `--base`, default `origin/next`), and
//! in a role directory (no `.git`) from what the sync wrote: `.changed` (files changed against the merge base),
//! `.synced` (`merge_base`, `content_tree`) and the merge base's source primed on the host (`~/wl/src/<merge base>`,
//! or `--base-src`). Without that source an added line is any line of a changed file (stricter, never laxer).

use crate::records::{self, View, ViewKind};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::time::{Instant, SystemTime};

/// `cargo xtask test`'s first argument from an escalated `affected` run whose prechecks ran every [`CHEAP_STEPS`]
/// entry green on the same tree: `test` then skips them (run once, not twice; TOOLING-PAPERCUTS, audit item 9).
pub(crate) const CHEAP_DONE: &str = "--cheap-steps-done";

/// The steps of the FULL tier that take seconds, in `test_steps` order (main.rs runs them from this list), with
/// `stubs` first (the FULL gate's own first step). `affected` runs these as prechecks of an escalated run.
pub(crate) const CHEAP_STEPS: &[&str] = &[
    "stubs", "purity", "unsafe-audit", "csys-audit", "env-audit", "opaque-audit", "crash-audit", "reexec-audit", "trace",
    "fuzz-check", "csys-gen-check", "abi-gen-check", "unicode-gen-check", "encodings-gen-check", "locale-gen-check",
    "native-gen-check", "headers-gen-check", "compat-gen-check", "math-gen-check", "remez-check", "tables-check",
];

/// Steps of `cargo xtask static` that run the same function as a [`CHEAP_STEPS`] entry (not run twice).
const STATIC_SAME_AS_CHEAP: &[(&str, &str)] = &[
    ("purity", "purity"), ("unsafe-audit", "unsafe-audit"), ("csys-audit", "csys-audit"), ("env-audit", "env-audit"),
    ("opaque-audit", "opaque-audit"), ("crash-audit", "crash-audit"), ("reexec-audit", "reexec-audit"),
    ("trace", "trace"), ("fuzz-check", "fuzz-check"), ("compat-gen", "compat-gen-check"), ("tables-fresh", "tables-check"),
];


/// The fix a red step names.
pub(crate) fn fix(name: &str) -> String {
    let regen = |g: &str| format!("run `cargo xtask {g}` and commit what it writes");
    match name {
        "stubs" => "run `cargo xtask stubs` and commit what it writes; a new test names its clause id or `no spec clause`".into(),
        "headers-gen-check" | "abi-gen-check" => "run `cargo xtask headers-gen` (it also runs abi-gen), then `cargo xtask stubs`, and commit".into(),
        "csys-gen-check" => regen("csys-gen"),
        "unicode-gen-check" => regen("unicode-gen"),
        "encodings-gen-check" => regen("encodings-gen"),
        "locale-gen-check" => regen("locale-gen"),
        "native-gen-check" => regen("native-gen"),
        "compat-gen-check" => regen("compat-gen"),
        "math-gen-check" => regen("math-gen"),
        "remez-check" => "run `cargo xtask remez <fit>` for the fit named above and commit the coefficients".into(),
        "tables-check" => regen("tables"),
        "trace" => "name the spec clause each new test covers (or `no spec clause`)".into(),
        "fuzz-check" => "make the fuzz harnesses build again (fuzz/)".into(),
        "memo-sites" => "derive the fact once, as a field of its record (the locale's `facts`, the CPU's start-up decision), instead of a memo or a raw item read; a truly local one needs a row in bench/waste/memo-sites.tsv with its reason".into(),
        "clippy" => "fix the lints (`cargo xtask clippy`; full output in target/precheck-clippy.log)".into(),
        "waste-counts" => "read only what the result needs (a bounded head or a cursor) and take the thread mode where a lock is; a limit is lowered, never raised, by a fixing brief (`cargo xtask waste-counts --reference` prints the reference; bench/waste/limits.tsv)".into(),
        "msrv" => "build with the declared minimum compiler (full output in target/precheck-msrv.log): use only what that release has, or raise rust-version and debian/control's Build-Depends together (a ruling: packagers build with it, D-X.185)".into(),
        n if n.starts_with("validation:") => "run the self-test named above (`bash <it>`) and fix it".into(),
        _ => "see the message above (the check's own text names the rule)".into(),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Level {
    Ok,
    Note,
    Wait,
    Red,
}

/// A check's outcome: its level and lines (`ok`: one summary; `red`: the problems).
#[derive(Debug)]
pub(crate) struct Verdict {
    pub level: Level,
    pub lines: Vec<String>,
}

impl Verdict {
    fn ok(s: impl Into<String>) -> Self {
        Verdict { level: Level::Ok, lines: vec![s.into()] }
    }
    fn from_problems(red: Vec<String>, wait: Vec<String>, notes: Vec<String>, ok: impl Into<String>) -> Self {
        if !red.is_empty() {
            Verdict { level: Level::Red, lines: red.into_iter().chain(wait).chain(notes).collect() }
        } else if !wait.is_empty() {
            Verdict { level: Level::Wait, lines: wait.into_iter().chain(notes).collect() }
        } else if !notes.is_empty() {
            Verdict { level: Level::Note, lines: notes }
        } else {
            Verdict::ok(ok)
        }
    }
}

/// Options of a run (the tests build these directly).
#[derive(Debug, Default, Clone)]
pub(crate) struct Opts {
    pub jobs: Vec<String>,
    pub head: Option<String>,
    pub only: Option<BTreeSet<String>>,
    /// `--skip`: the checks not run (the complement of `--only`; `cheap` names every [`CHEAP_STEPS`] entry).
    pub skip: BTreeSet<String>,
    pub base: String,
    pub logs: PathBuf,
    pub base_src: Option<PathBuf>,
    pub host: String,
    pub story: Option<String>,
}

const USAGE: &str = "usage: cargo xtask precheck [--jobs <label>,...] [--head <sha>] [--only <check>,...] [--skip <check>,...] [--base <ref>] [--logs <dir>] [--base-src <dir>] [--host <name>] [--story <id>]";

pub fn main(root: &Path, args: &[String]) -> ExitCode {
    let opts = match parse_args(args) {
        Ok(o) => o,
        Err(e) => {
            eprintln!("precheck: {e}\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    let started = Instant::now();
    let mut worst = Level::Ok;
    let mut reds: Vec<String> = Vec::new();
    let mut waits: Vec<String> = Vec::new();
    let mut n = 0usize;
    let mut report = |name: &str, secs: f64, v: Verdict| {
        n += 1;
        print_verdict(name, secs, &v);
        match v.level {
            Level::Red => reds.push(name.to_string()),
            Level::Wait => waits.push(name.to_string()),
            _ => {}
        }
        worst = worst.max(v.level);
    };
    for (name, secs, v) in run_checks(root, &opts) {
        report(&name, secs, v);
    }
    let partial = partial_note(&opts);
    let total = started.elapsed().as_secs_f64();
    match worst {
        Level::Red => {
            println!("precheck: RED: {} ({n} checks, {total:.0}s){partial}: fix each red above; a hand-back with a red precheck is NOT READY", reds.join(", "));
            ExitCode::FAILURE
        }
        Level::Wait => {
            println!("precheck: WAIT: {} ({n} checks, {total:.0}s){partial}: no red, but a named job has not ended; jobwait it, or hand back PENDING JOBS", waits.join(", "));
            ExitCode::from(3)
        }
        _ => {
            println!("precheck: GREEN ({n} checks, {total:.0}s){partial}");
            ExitCode::SUCCESS
        }
    }
}

fn print_verdict(name: &str, secs: f64, v: &Verdict) {
    match v.level {
        Level::Ok => println!("precheck: {name} ok ({secs:.1}s){}", v.lines.first().filter(|l| !l.is_empty()).map(|l| format!(": {l}")).unwrap_or_default()),
        Level::Note => {
            for l in &v.lines {
                println!("precheck: {name} note ({secs:.1}s): {l}");
            }
        }
        Level::Wait => {
            for l in &v.lines {
                println!("precheck: {name} WAIT ({secs:.1}s): {l}");
            }
        }
        Level::Red => {
            for l in &v.lines {
                println!("precheck: {name} RED ({secs:.1}s): {l}");
            }
        }
    }
}

fn parse_args(args: &[String]) -> Result<Opts, String> {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    let mut o = Opts { base: "origin/next".into(), logs: home.join("logs"), host: own_host(), ..Opts::default() };
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut val = || it.next().cloned().ok_or_else(|| format!("{a} needs a value"));
        match a.as_str() {
            "--jobs" => o.jobs.extend(split_jobs(&val()?)),
            "--head" => o.head = Some(val()?),
            "--only" => o.only = Some(val()?.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()),
            "--skip" => o.skip.extend(val()?.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty())),
            "--base" => o.base = val()?,
            "--logs" => o.logs = PathBuf::from(val()?),
            "--base-src" => o.base_src = Some(PathBuf::from(val()?)),
            "--host" => o.host = val()?,
            "--story" => o.story = Some(val()?),
            x => return Err(format!("unknown argument `{x}`")),
        }
    }
    let known = check_names();
    for (flag, set) in [("--only", o.only.as_ref()), ("--skip", Some(&o.skip))] {
        if let Some(bad) = set.into_iter().flatten().find(|c| !known.contains(c.as_str()) && c.as_str() != "cheap") {
            return Err(format!("{flag}: unknown check `{bad}` (known: cheap, {})", known.iter().copied().collect::<Vec<_>>().join(", ")));
        }
    }
    if o.only.is_some() && !o.skip.is_empty() {
        return Err("--only and --skip exclude each other".into());
    }
    Ok(o)
}

/// The checks `ops handback-check` runs itself on the head merged with next, so a precheck that skips only these is
/// still a hand-back precheck.
const MERGED_ELSEWHERE: &[&str] = &["static", "clippy"];

/// The verdict line's qualifier: empty for every check; partial for `--only`, or for a `--skip` of anything beyond
/// [`MERGED_ELSEWHERE`]; a skip of those alone names them and why, and stays a hand-back precheck.
fn partial_note(opts: &Opts) -> String {
    if opts.only.is_some() {
        return " (partial: --only; not a hand-back precheck)".into();
    }
    if opts.skip.is_empty() {
        return String::new();
    }
    let list = opts.skip.iter().cloned().collect::<Vec<_>>().join(", ");
    if opts.skip.iter().all(|s| MERGED_ELSEWHERE.contains(&s.as_str())) {
        format!(" (skipped: {list}; `ops handback-check` runs them on the head merged with next)")
    } else {
        format!(" (partial: --skip {list}; not a hand-back precheck)")
    }
}

/// `a, b (remark), host:c` -> labels; remarks in parentheses are dropped, as the hand-back's JOBS: line allows.
fn split_jobs(s: &str) -> Vec<String> {
    let mut out = String::new();
    let mut depth = 0;
    for ch in s.chars() {
        match ch {
            '(' => depth += 1,
            ')' => depth = (depth - 1i32).max(0),
            c if depth == 0 => out.push(c),
            _ => {}
        }
    }
    out.split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect()
}

fn own_host() -> String {
    fs::read_to_string("/proc/sys/kernel/hostname").map(|h| h.trim().split('.').next().unwrap_or("").to_string()).unwrap_or_default()
}

fn check_names() -> BTreeSet<&'static str> {
    let mut s: BTreeSet<&'static str> = CHEAP_STEPS.iter().copied().collect();
    s.extend([
        "validation", "static", "waste-counts", "placeholders", "train-owned", "slice-contract", "health",
        "comment-lint", "jobs", "head", "clippy", "msrv",
    ]);
    s
}

fn wanted(opts: &Opts, name: &str) -> bool {
    if opts.skip.contains(name) || (opts.skip.contains("cheap") && CHEAP_STEPS.contains(&name)) {
        return false;
    }
    match &opts.only {
        None => true,
        Some(set) => set.contains(name) || (set.contains("cheap") && CHEAP_STEPS.contains(&name)),
    }
}

type CheckFn = fn(&Path, &Opts) -> Verdict;

/// Every selected check, in order: (name, seconds, verdict).
pub(crate) fn run_checks(root: &Path, opts: &Opts) -> Vec<(String, f64, Verdict)> {
    let mut out = Vec::new();
    let mut timed = |name: &str, f: &mut dyn FnMut() -> Verdict| {
        let t = Instant::now();
        let v = f();
        out.push((name.to_string(), t.elapsed().as_secs_f64(), v));
    };
    for &step in CHEAP_STEPS {
        if !wanted(opts, step) {
            continue;
        }
        timed(step, &mut || {
            let before = if step == "stubs" { Some(stubs_snapshot(root)) } else { None };
            let r = crate::cheap_step(root, step);
            let rewrote: Vec<String> = before.map(|b| changed_paths(&b, &stubs_snapshot(root))).unwrap_or_default();
            step_verdict(step, r, &rewrote)
        });
    }
    if wanted(opts, "validation") {
        for s in crate::affected::VALIDATION_SELF_TESTS {
            let name = format!("validation:{s}");
            timed(&name, &mut || match Command::new("bash").arg(s).current_dir(root).output() {
                Ok(o) if o.status.success() => Verdict::ok(""),
                Ok(o) => Verdict { level: Level::Red, lines: vec![format!("{s}: {} ({})", o.status, first_lines(&String::from_utf8_lossy(&o.stderr), 3)), format!("fix: {}", fix(&name))] },
                Err(e) => Verdict { level: Level::Red, lines: vec![format!("cannot run bash {s}: {e}")] },
            });
        }
    }
    if wanted(opts, "static") {
        timed("static", &mut || static_verdict(root, opts));
    }
    if wanted(opts, "waste-counts") {
        timed("waste-counts", &mut || match crate::waste_counts(root) {
            Ok((red, notes, ok)) => {
                let red = if red.is_empty() { red } else { red.into_iter().chain([format!("fix: {}", fix("waste-counts"))]).collect() };
                Verdict::from_problems(red, vec![], notes, ok)
            }
            Err(e) => Verdict { level: Level::Red, lines: vec![format!("cannot count: {e}"), format!("fix: {}", fix("waste-counts"))] },
        });
    }
    let needs_changes = ["placeholders", "train-owned", "slice-contract"].iter().any(|c| wanted(opts, c));
    let changes = if needs_changes { Some(Changes::find(root, opts)) } else { None };
    if wanted(opts, "placeholders") {
        timed("placeholders", &mut || match &changes {
            Some(Ok(c)) => placeholder_verdict(c, opts),
            Some(Err(e)) => Verdict { level: Level::Red, lines: vec![format!("cannot tell the branch's changes: {e}")] },
            None => Verdict::ok(""),
        });
    }
    if wanted(opts, "train-owned") {
        timed("train-owned", &mut || match &changes {
            Some(Ok(c)) => train_owned_verdict(root, c),
            Some(Err(e)) => Verdict { level: Level::Red, lines: vec![format!("cannot tell the branch's changes: {e}")] },
            None => Verdict::ok(""),
        });
    }
    if wanted(opts, "slice-contract") {
        timed("slice-contract", &mut || match &changes {
            Some(Ok(c)) => {
                let synced = read_kv(&root.join(".synced"));
                let story = opts.story.clone().or_else(|| synced.get("story").cloned()).unwrap_or_default();
                let rulings = generator_rulings(&fs::read_to_string(root.join(GENERATOR_RULINGS)).unwrap_or_default(), c);
                let (red, notes) = slice_contract_problems(&story, c, &rulings);
                Verdict::from_problems(red, vec![], notes, "no header slice change to the shared generator")
            }
            Some(Err(e)) => Verdict { level: Level::Red, lines: vec![format!("cannot tell the branch's changes: {e}")] },
            None => Verdict::ok(""),
        });
    }
    let tail: [(&str, CheckFn); 6] = [
        ("health", health_verdict),
        ("comment-lint", comment_lint_verdict),
        ("jobs", jobs_verdict),
        ("head", head_verdict),
        ("clippy", |r, _| clippy_verdict(r)),
        ("msrv", |r, _| msrv_verdict(r)),
    ];
    for (name, check) in tail {
        if wanted(opts, name) {
            timed(name, &mut || check(root, opts));
        }
    }
    out
}

/// `cargo xtask static` but the checks run elsewhere in precheck: the cheap steps, and `health-sites` when `health`
/// runs (the same per-site rules with the comparison).
fn static_verdict(root: &Path, opts: &Opts) -> Verdict {
    let same: BTreeSet<&str> = STATIC_SAME_AS_CHEAP.iter().filter(|(_, c)| wanted(opts, c)).map(|(s, _)| *s).collect();
    let mut red = Vec::new();
    let mut ran = 0;
    for (name, f) in crate::static_list() {
        if same.contains(name) || (name == "health-sites" && wanted(opts, "health")) {
            continue;
        }
        ran += 1;
        if let Err(e) = f(root) {
            red.push(format!("{name} FAILED: {}", first_lines(&e, 3)));
        }
    }
    if !red.is_empty() {
        red.push("fix: each FAILED check's message names its rule (`cargo xtask static` for the full text)".into());
    }
    Verdict::from_problems(red, vec![], vec![], format!("{ran} checks (the rest ran above)"))
}

/// A cheap step's verdict: red when it failed, or when it passed but rewrote files (`stubs`: the committed tree is
/// then not the one the gate tests, which runs `stubs` first).
fn step_verdict(step: &str, r: Result<(), String>, rewrote: &[String]) -> Verdict {
    match r {
        Err(e) => Verdict { level: Level::Red, lines: vec![first_lines(&e, 4), format!("fix: {}", fix(step))] },
        Ok(()) if !rewrote.is_empty() => Verdict { level: Level::Red, lines: vec![format!("stubs rewrote {} (the committed tree is not what the gate tests)", list5(rewrote)), format!("fix: {}", fix(step))] },
        Ok(()) => Verdict::ok(""),
    }
}

fn first_lines(s: &str, n: usize) -> String {
    s.lines().map(str::trim).filter(|l| !l.is_empty()).take(n).collect::<Vec<_>>().join(" | ")
}

fn list5(v: &[String]) -> String {
    let mut s = v.iter().take(5).cloned().collect::<Vec<_>>().join(", ");
    if v.len() > 5 {
        s.push_str(&format!(", ... ({} in all)", v.len()));
    }
    s
}

// --- stubs: what it may rewrite ------------------------------------------------------------------------------------

/// Content hashes of the files `cargo xtask stubs` writes: `spec/{clauses,symbols,primitives}.tsv` and the test files
/// of every crate.
fn stubs_snapshot(root: &Path) -> BTreeMap<PathBuf, (u64, u64)> {
    let mut out = BTreeMap::new();
    let mut files: Vec<PathBuf> = ["clauses", "symbols", "primitives"].iter().map(|f| root.join(format!("spec/{f}.tsv"))).collect();
    if let Ok(rd) = fs::read_dir(root.join("crates")) {
        for e in rd.flatten() {
            walk_files(&e.path().join("tests"), &mut files);
        }
    }
    for f in files {
        if let Ok(b) = fs::read(&f) {
            let mut h = DefaultHasher::new();
            b.hash(&mut h);
            out.insert(f.strip_prefix(root).map(Path::to_path_buf).unwrap_or(f), (b.len() as u64, h.finish()));
        }
    }
    out
}

fn walk_files(dir: &Path, out: &mut Vec<PathBuf>) {
    if let Ok(rd) = fs::read_dir(dir) {
        for e in rd.flatten() {
            let p = e.path();
            match e.file_type() {
                Ok(t) if t.is_dir() => walk_files(&p, out),
                Ok(t) if t.is_file() => out.push(p),
                _ => {}
            }
        }
    }
}

fn changed_paths(a: &BTreeMap<PathBuf, (u64, u64)>, b: &BTreeMap<PathBuf, (u64, u64)>) -> Vec<String> {
    let keys: BTreeSet<&PathBuf> = a.keys().chain(b.keys()).collect();
    keys.into_iter().filter(|k| a.get(*k) != b.get(*k)).map(|k| k.display().to_string()).collect()
}

// --- the branch's changes --------------------------------------------------------------------------------------------

/// What the branch changed: files and, per file, the lines it added (relative to the merge base).
#[derive(Debug, Default)]
pub(crate) struct Changes {
    pub files: Vec<String>,
    pub added: BTreeMap<String, Vec<String>>,
    /// Files whose content equals the merge base's (restored), when that can be told.
    pub same_as_base: BTreeSet<String>,
    pub notes: Vec<String>,
    /// The merge base's commit, when known (git, or the role's `.synced`).
    pub merge_base: Option<String>,
}

/// The merge base's source primed on the host (`--base-src`, else `~/wl/src/<merge_base of .synced>`).
fn base_src(root: &Path, opts: &Opts) -> Option<PathBuf> {
    base_src_of(opts, synced_merge_base(root).as_deref())
}

/// `base_src` given the role's merge base (`synced_merge_base`).
fn base_src_of(opts: &Opts, merge_base: Option<&str>) -> Option<PathBuf> {
    opts.base_src.clone().or_else(|| Some(std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default().join("wl/src").join(merge_base?)))
}

/// The role's merge base (`merge_base` of `.synced`), when set.
fn synced_merge_base(root: &Path) -> Option<String> {
    read_kv(&root.join(".synced")).remove("merge_base").filter(|s| !s.is_empty())
}

impl Changes {
    fn find(root: &Path, opts: &Opts) -> Result<Changes, String> {
        if root.join(".git").exists() {
            return Changes::from_git(root, &opts.base);
        }
        let merge_base = synced_merge_base(root);
        let base_src = base_src_of(opts, merge_base.as_deref());
        let list = fs::read_to_string(root.join(".changed")).map_err(|e| format!("no .git and no .changed ({e}): sync the role with --base"))?;
        Ok(Changes { merge_base, ..Changes::from_role(root, &list, base_src.as_deref()) })
    }

    fn from_git(root: &Path, base: &str) -> Result<Changes, String> {
        let git = |args: &[&str]| -> Result<String, String> {
            let o = Command::new("git").current_dir(root).args(args).output().map_err(|e| format!("git: {e}"))?;
            if !o.status.success() {
                return Err(format!("git {}: {}", args.join(" "), first_lines(&String::from_utf8_lossy(&o.stderr), 2)));
            }
            Ok(String::from_utf8_lossy(&o.stdout).into_owned())
        };
        let mb = git(&["merge-base", "HEAD", base])?.trim().to_string();
        let mut c = Changes { merge_base: Some(mb.clone()), ..Changes::default() };
        let mut files: BTreeSet<String> = git(&["diff", "--name-only", &mb])?.lines().map(str::to_string).collect();
        let untracked: Vec<String> = git(&["ls-files", "-o", "--exclude-standard"])?.lines().map(str::to_string).collect();
        let mut cur = String::new();
        for ln in git(&["diff", "-U0", "--no-color", &mb])?.lines() {
            if let Some(f) = ln.strip_prefix("+++ ") {
                cur = f.strip_prefix("b/").unwrap_or(f).to_string();
            } else if let Some(l) = ln.strip_prefix('+') {
                c.added.entry(cur.clone()).or_default().push(l.to_string());
            }
        }
        for f in &untracked {
            let text = fs::read(root.join(f)).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
            c.added.insert(f.clone(), text.lines().map(str::to_string).collect());
        }
        files.extend(untracked);
        c.files = files.into_iter().collect();
        Ok(c)
    }

    /// A role directory: `.changed` names the files; a line is added when the merge base's copy of the file lacks it
    /// (all lines when there is no base source: stricter, never laxer).
    pub(crate) fn from_role(root: &Path, changed: &str, base_src: Option<&Path>) -> Changes {
        let mut c = Changes::default();
        let base_ok = base_src.filter(|b| b.is_dir());
        if base_ok.is_none() {
            c.notes.push(format!("no merge-base source ({}): every line of a changed file counts as added", base_src.map_or("none".into(), |b| b.display().to_string())));
        }
        for f in changed.lines().map(str::trim).filter(|l| !l.is_empty()) {
            c.files.push(f.to_string());
            let Ok(new) = fs::read(root.join(f)) else { continue };
            let new = String::from_utf8_lossy(&new).into_owned();
            let old = base_ok.and_then(|b| fs::read(b.join(f)).ok()).map(|b| String::from_utf8_lossy(&b).into_owned());
            if old.as_deref() == Some(new.as_str()) {
                c.same_as_base.insert(f.to_string());
                continue;
            }
            let old_lines: BTreeSet<&str> = old.as_deref().map(|o| o.lines().collect()).unwrap_or_default();
            let added: Vec<String> = new.lines().filter(|l| !old_lines.contains(l)).map(str::to_string).collect();
            if !added.is_empty() {
                c.added.insert(f.to_string(), added);
            }
        }
        c
    }
}

/// CI's PLACEHOLDER_RE: `COMPAT`, `D` or `SR`, a hyphen and `NEW`, as whole words.
pub(crate) fn has_placeholder(line: &str) -> bool {
    let b = line.as_bytes();
    let word = |c: u8| c.is_ascii_alphanumeric() || c == b'_';
    let mut i = 0;
    while let Some(p) = line[i..].find("-NEW") {
        let at = i + p;
        let end = at + 4;
        let after_ok = end >= b.len() || !word(b[end]);
        let pre = &line[..at];
        let hit = ["COMPAT", "D", "SR"].iter().any(|w| pre.ends_with(w) && (pre.len() == w.len() || !word(b[pre.len() - w.len() - 1])));
        if hit && after_ok {
            return true;
        }
        i = end;
    }
    false
}

/// An added docs row that names an id as not yet given (rules: "A row in docs/ must name a real id, never 'pending'
/// or 'assigned when it lands'").
pub(crate) fn docs_unassigned_id(line: &str) -> bool {
    let l = line.to_ascii_lowercase();
    l.contains("assigned when it lands") || ["compat-", "d-x.", "sr-"].iter().any(|p| ["tbd", "pending", "xx", "?", "next"].iter().any(|s| l.contains(&format!("{p}{s}"))))
}

const PLACEHOLDER_EXEMPT: &[&str] = &["handoff/", "xtask/src/records/", "tools/records_import.py"];
const DOCS_ID_FILES: &[&str] = &["docs/differences-from-glibc.md", "docs/compat-flags.md"];
/// The fragments of `docs/differences-from-glibc.md` (D-X.194): a row is written there, so its ids are checked there.
const DOCS_ID_DIR: &str = "docs/differences.d/";

fn placeholder_verdict(c: &Changes, opts: &Opts) -> Verdict {
    let story = opts.story.clone().unwrap_or_else(|| "<your story>".into());
    let mut red = Vec::new();
    let mut notes = c.notes.clone();
    for (f, lines) in &c.added {
        if PLACEHOLDER_EXEMPT.iter().any(|p| f.starts_with(p)) {
            continue;
        }
        for l in lines {
            if has_placeholder(l) {
                if f.starts_with("records/pending/") {
                    notes.push(format!("pending record {f}: the coordinator assigns its id; CI holds the branch until then"));
                    break;
                }
                red.push(format!("placeholder {f}: {}: reserve the id (`python3 ~/src/liella-ops/bin/ops reserve --story {story} COMPAT` or `D-X`) and use it, or move the record to records/pending/", l.trim().chars().take(120).collect::<String>()));
            } else if (DOCS_ID_FILES.contains(&f.as_str()) || f.starts_with(DOCS_ID_DIR)) && docs_unassigned_id(l) {
                red.push(format!("unassigned id {f}: {}: a docs row names a real id (`ops reserve --story {story} COMPAT`)", l.trim().chars().take(120).collect::<String>()));
            }
        }
    }
    Verdict::from_problems(red, vec![], notes, format!("{} changed files", c.files.len()))
}

/// The generated views only the train writes (CI `train_owned_files`): `path = "..."` lines of records/views.toml,
/// KERNELS.md, the code-health trend view, the codemap symbol table. Empty without records/views.toml.
pub(crate) fn train_owned_files(root: &Path) -> Vec<String> {
    let Ok(text) = fs::read_to_string(root.join("records/views.toml")) else { return Vec::new() };
    let mut out: Vec<String> = text
        .lines()
        .filter_map(|l| {
            let l = l.trim();
            let rest = l.strip_prefix("path")?.trim_start().strip_prefix('=')?.trim();
            Some(rest.strip_prefix('"')?.strip_suffix('"')?.to_string())
        })
        .collect();
    out.push("crates/math/KERNELS.md".into());
    out.push("validation/code-health.tsv".into());
    if root.join("docs/codemap/symbols.tsv").exists() {
        out.push("docs/codemap/symbols.tsv".into());
    }
    out.dedup();
    out
}

/// The shared header generator (plan/headers.md 4.1): the emitter modules and the shared check driver. A header slice
/// adds data only: templates, its rows under `headers/slices/`, its checks under `spec/tools/header_checks/`, its
/// marker registrations in `xtask/src/headers/slices/<s>.rs`.
pub(crate) fn shared_header_generator(f: &str) -> bool {
    f == "xtask/src/headers.rs" || f == "spec/tools/header_check.py" || (f.starts_with("xtask/src/headers/") && f.ends_with(".rs") && !f.starts_with("xtask/src/headers/slices/"))
}

/// Accepted rulings on a header slice chain's change to the shared generator (SLICE-CONTRACT-CARRY): one row per
/// (chain, file), so a continuation of the chain does not ask again for what was already ruled on.
pub(crate) const GENERATOR_RULINGS: &str = "plan/headers-generator-rulings.tsv";

/// One accepted ruling: the chain's first story id, a shared generator file, the ruling's reference.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct GeneratorRuling {
    pub chain: String,
    pub file: String,
    pub ruling: String,
}

/// The rows of [`GENERATOR_RULINGS`] (tab-separated `chain`, `file`, `ruling`; `#` lines and the `chain` header
/// skipped). A row the branch itself adds does not count (a ruling is on the merge base before a story relies on it),
/// and neither does a row without a ruling reference or one naming a placeholder (`NEW`, `TBD`, `?`).
pub(crate) fn generator_rulings(text: &str, c: &Changes) -> Vec<GeneratorRuling> {
    let added: BTreeSet<&str> = c.added.get(GENERATOR_RULINGS).map(|v| v.iter().map(|l| l.trim_end()).collect()).unwrap_or_default();
    text.lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('#') && !added.contains(l.trim_end()))
        .filter_map(|l| {
            let mut f = l.split('\t').map(str::trim);
            let (chain, file, ruling) = (f.next()?, f.next()?, f.next().unwrap_or(""));
            let placeholder = ruling.is_empty() || ["NEW", "TBD", "?"].iter().any(|p| ruling.contains(p));
            (chain != "chain" && !chain.is_empty() && !file.is_empty() && !placeholder)
                .then(|| GeneratorRuling { chain: chain.into(), file: file.into(), ruling: ruling.into() })
        })
        .collect()
}

/// `story` is the chain's first story or one of its continuations (`<chain>-<n>`), case aside.
fn in_chain(story: &str, chain: &str) -> bool {
    let (s, ch) = (story.to_ascii_lowercase(), chain.to_ascii_lowercase());
    s == ch || s.strip_prefix(&ch).and_then(|r| r.strip_prefix('-')).is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// `slice-contract`: a header slice story (`SL-HEADERS-*`) whose branch changes the shared generator is red, with a
/// `RULING NEEDED` line naming the files, so the change is ruled on instead of meeting another slice's in a merge.
/// A file an accepted ruling of the story's chain names ([`generator_rulings`]) is a note instead; any other file stays
/// red. Returns (red lines, notes).
pub(crate) fn slice_contract_problems(story: &str, c: &Changes, rulings: &[GeneratorRuling]) -> (Vec<String>, Vec<String>) {
    if !story.to_ascii_lowercase().starts_with("sl-headers-") {
        return (Vec::new(), Vec::new());
    }
    let ruled = |f: &str| rulings.iter().find(|r| r.file == f && in_chain(story, &r.chain));
    let (mut files, mut notes) = (Vec::new(), Vec::new());
    for f in c.files.iter().filter(|f| shared_header_generator(f) && !c.same_as_base.contains(*f)) {
        match ruled(f) {
            Some(r) => notes.push(format!("note: {story} changes the shared header generator file {f}, ruled on for chain {} ({}; {GENERATOR_RULINGS})", r.chain, r.ruling)),
            None => files.push(f.as_str()),
        }
    }
    if files.is_empty() {
        return (Vec::new(), notes);
    }
    let red = vec![
        format!("RULING NEEDED: header slice {story} changes the shared header generator: {}", files.join(", ")),
        format!("fix: a slice adds data only (templates, headers/slices/, spec/tools/header_checks/, xtask/src/headers/slices/<s>.rs; plan/headers.md 4.1): move the change to a generator story, or hand back with it as RULING NEEDED and your recommendation (an accepted ruling is a row of {GENERATOR_RULINGS}, landed before a continuation relies on it)"),
    ];
    (red, notes)
}

/// What a story edits instead of the train-owned view `f`: what the train renders it from. A view of
/// `records/views.toml` (`views`, from [`records::load_views`]; `None` when it does not load) names its records, its
/// fragments or its section files, and its head/tail prose; the other three are rendered from code.
pub(crate) fn train_owned_source(views: Option<&[View]>, f: &str) -> String {
    match f {
        "crates/math/KERNELS.md" => return "the doc comments of the crates/math/src/fast* kernels (`cargo xtask kernel-index` renders it out of tree)".into(),
        "docs/codemap/symbols.tsv" => return "the code and spec it maps (`cargo xtask codemap` renders it out of tree)".into(),
        "validation/code-health.tsv" => return "the code it measures (`cargo xtask health --tsv <file>` renders it; the train regenerates it at each landing)".into(),
        _ => {}
    }
    let Some(v) = views.and_then(|vs| vs.iter().find(|v| v.path == f)) else {
        return "its records under records/ (a new one: `ops reserve --story <story> <series>`, then `cargo xtask records new <kind> <id>`)".into();
    };
    let dir = v.dir.as_deref().unwrap_or("?");
    let mut what = match v.kind {
        ViewKind::Table(k) => {
            let series = if v.series.len() == 1 { v.series[0].clone() } else { format!("<{}>", if v.series.is_empty() { "series".to_string() } else { v.series.join(" or ") }) };
            format!(
                "its {} records in records/{}/ (view {}; a new one: reserve its id with `ops reserve --story <story> {series}`, then `cargo xtask records new {} <id>`)",
                k.name(),
                k.dir(),
                v.name,
                k.name()
            )
        }
        ViewKind::Differences => format!("its fragments in {dir}/ (one per row)"),
        ViewKind::Index => format!("the `## <n>. <title>` heading in the head file of each section view in {dir}/"),
    };
    let prose: Vec<&str> = [Some(v.head.as_str()), v.tail.as_deref()].into_iter().flatten().filter(|p| !p.is_empty()).collect();
    if !prose.is_empty() {
        what.push_str(&format!(" and its prose in {}", prose.join(", ")));
    }
    what
}

/// `train-owned`: a changed generated view is a NOTE (the dispatcher restores it at hand-back), naming the file, the
/// exact restore command (the merge base when known, else the `git merge-base` expression) and what to edit instead.
fn train_owned_verdict(root: &Path, c: &Changes) -> Verdict {
    let owned: BTreeSet<String> = train_owned_files(root).into_iter().collect();
    let changed: Vec<&String> = c.files.iter().filter(|f| owned.contains(*f) && !c.same_as_base.contains(*f)).collect();
    let views = if changed.is_empty() { None } else { records::load_views(root).ok() };
    let base = c.merge_base.as_deref().unwrap_or("$(git merge-base HEAD origin/next)");
    let notes: Vec<String> = changed
        .iter()
        .map(|f| format!("note: train-owned view {f} changed (the train generates it; the dispatcher restores it at hand-back): restore it now with `git checkout {base} -- {f}`; to change it, edit {}", train_owned_source(views.as_deref(), f)))
        .collect();
    Verdict::from_problems(vec![], vec![], notes, format!("{} generated views checked", owned.len()))
}

// --- jobs -------------------------------------------------------------------------------------------------------------

use crate::changed::read_kv;

/// A job's label: only a name (the one given to `~/bin/jobrun`), the key of its `jobs.tsv` row, its log and its tested
/// record. It has no text methods: what a job is comes from what jobrun recorded (its kind, rc, tested record), never
/// from the label's text (D-X.239).
mod job_label {
    use std::fmt;
    use std::path::{Path, PathBuf};

    #[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
    pub(super) struct JobLabel(String);

    impl JobLabel {
        pub(super) fn new(s: &str) -> Self {
            JobLabel(s.to_string())
        }
        /// The label `~/bin/jobrun` stores a job typed as `typed` under in a role whose `.synced` names `story`: the
        /// rule of `~/bin/joblabel --story` (lower case; for a story id with a capital letter, `<story-id>-` in front
        /// unless the label already starts with the id followed by `-`, `.`, `_` or nothing). A label given in full
        /// stays as it is (case aside).
        pub(super) fn stored(story: &str, typed: &str) -> Self {
            let (l, want) = (typed.to_ascii_lowercase(), story.to_ascii_lowercase());
            let full = l
                .strip_prefix(want.as_str())
                .is_some_and(|rest| rest.is_empty() || rest.starts_with(['-', '.', '_']));
            if story.bytes().any(|c| c.is_ascii_uppercase()) && !full {
                return JobLabel(format!("{want}-{l}"));
            }
            JobLabel(l)
        }
        /// `dir/<label><suffix>`.
        pub(super) fn file_in(&self, dir: &Path, suffix: &str) -> PathBuf {
            dir.join(format!("{}{suffix}", self.0))
        }
    }

    impl fmt::Display for JobLabel {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str(&self.0)
        }
    }
}
use job_label::JobLabel;

/// The kind a job that measures the merge base on purpose is run as (`jobrun <label> baseline -- ...`).
const BASELINE_KIND: &str = "baseline";

/// Why a `baseline` job's tested record (the role's `.synced` copied when the job started) is not a clean sync of
/// exactly the merge base, or None when it is (D-X.239).
fn baseline_problem(tested: &BTreeMap<String, String>) -> Option<String> {
    let head = tested.get("head").map(String::as_str).unwrap_or_default();
    if head.len() != 40 || !head.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Some("no tested head".into());
    }
    let Some(mb) = tested.get("merge_base").map(String::as_str).filter(|m| !m.is_empty()) else {
        return Some("no merge_base in its tested record: synced without --base".into());
    };
    if mb != head {
        return Some(format!("it tested {}, the merge base is {}", &head[..9], mb.get(..9).unwrap_or(mb)));
    }
    if !tested.get("tree").is_some_and(|t| t.ends_with("-clean")) {
        return Some("synced from a dirty worktree".into());
    }
    None
}

/// The labels the typed `labels` name on this host, with the last `jobs.tsv` row of each: a label is looked up first
/// as jobrun stores it in a role of `story` ([`JobLabel::stored`]), then exactly as typed (a job run outside a role
/// keeps that one). With neither a row nor a log, the stored label (its "no job" names it).
fn stored_jobs(logs: &Path, story: &str, labels: &[&str]) -> (BTreeSet<JobLabel>, BTreeMap<JobLabel, (String, i64)>) {
    let candidates = |l: &str| {
        let (stored, given) = (JobLabel::stored(story, l), JobLabel::new(l));
        if stored == given { vec![stored] } else { vec![stored, given] }
    };
    let all: BTreeSet<JobLabel> = labels.iter().flat_map(|l| candidates(l)).collect();
    let rows = jobs_rows(logs, &all);
    let known = |j: &&JobLabel| rows.contains_key(*j) || j.file_in(logs, ".log").exists();
    let mine = labels
        .iter()
        .map(|l| {
            let c = candidates(l);
            c.iter().find(known).unwrap_or(&c[0]).clone()
        })
        .collect();
    (mine, rows)
}

/// The last `jobs.tsv` row per label: (kind, rc).
fn jobs_rows(logs: &Path, labels: &BTreeSet<JobLabel>) -> BTreeMap<JobLabel, (String, i64)> {
    let mut out = BTreeMap::new();
    for line in fs::read_to_string(logs.join("jobs.tsv")).unwrap_or_default().lines() {
        let f: Vec<&str> = line.split('\t').collect();
        if f.len() < 5 || !labels.contains(&JobLabel::new(f[0])) {
            continue;
        }
        if let Ok(rc) = f[4].trim().parse::<i64>() {
            out.insert(JobLabel::new(f[0]), (f[1].to_string(), rc));
        }
    }
    out
}

/// The failure lines of a job's log worth showing (the summary's FAILED lines, its verdict, errors, survivors).
fn log_digest(log: &str) -> String {
    let keep = |l: &str| l.starts_with("FAILED: ") || l.starts_with("affected: ") || l.starts_with("error") || l.contains("SURVIVED") || l.contains("panicked at") || l.starts_with("xtask ");
    let v: Vec<&str> = log.lines().map(str::trim).filter(|l| keep(l)).take(4).collect();
    if v.is_empty() { "no failure line in the log; read it".into() } else { v.join(" | ") }
}

/// The top-level directories a prose-only difference may touch; with `*.md` anywhere, the verifier's TESTED_EXCLUDES
/// (liella-ops `dispatcher.tested_diff`). The one definition here: [`is_prose`] and [`prose_pathspecs`] read it.
const PROSE_DIRS: [&str; 4] = ["handoff", "docs", "records", "results"];

/// Paths a prose-only difference may touch (the verifier's TESTED_EXCLUDES).
pub(crate) fn is_prose(path: &str) -> bool {
    PROSE_DIRS.iter().any(|p| path == *p || path.starts_with(&format!("{p}/"))) || path.ends_with(".md")
}

/// [`is_prose`] as git exclude pathspecs (`:!handoff/` ... `:!*.md`), exactly TESTED_EXCLUDES.
fn prose_pathspecs() -> Vec<String> {
    PROSE_DIRS.iter().map(|d| format!(":!{d}/")).chain([":!*.md".to_string()]).collect()
}

/// The files `a` and `b` (commits or trees) differ in outside prose: `git diff --name-only a b` with
/// [`prose_pathspecs`], the verifier's tested rule. None: git could not tell (an object not in this checkout).
fn git_code_diff(root: &Path, a: &str, b: &str) -> Option<Vec<String>> {
    let mut args: Vec<String> = ["diff", "--name-only", a, b, "--", "."].iter().map(|s| s.to_string()).collect();
    args.extend(prose_pathspecs());
    let o = Command::new("git").current_dir(root).args(&args).output().ok()?;
    if !o.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&o.stdout).lines().filter(|l| !l.trim().is_empty()).map(str::to_string).collect())
}

/// The ignore patterns of one `.gitignore`: (the directory it sits in, as a `dir/` prefix or "" at the root, its
/// patterns). Negations (`!`) are not read: an entry they would keep counts as ignored, which errs only on paths
/// the tree marks as build output.
type Ignores = Vec<(String, Vec<String>)>;

fn read_ignores(root: &Path, dir: &str, into: &mut Ignores) {
    let p = if dir.is_empty() { root.join(".gitignore") } else { root.join(dir).join(".gitignore") };
    let Ok(text) = fs::read_to_string(p) else { return };
    let pats: Vec<String> = text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#') && !l.starts_with('!')).map(str::to_string).collect();
    into.push((if dir.is_empty() { String::new() } else { format!("{dir}/") }, pats));
}

/// The role-local names (`tools/role-local-files`): the role-root entries the sync never copies and leaves out of the
/// content tree. liella-ops' sync_role.sh reads the same file, so the two cannot drift apart.
const ROLE_LOCAL_FILES: &str = include_str!("../../tools/role-local-files");

/// The names of [`ROLE_LOCAL_FILES`]: its lines, trimmed, without blank lines and `#` comments.
fn role_local_names() -> impl Iterator<Item = &'static str> {
    ROLE_LOCAL_FILES.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#'))
}

/// The role-root entries the sync never copies ([`role_local_names`]) or the tree ignores (each `.gitignore` for
/// the paths below its own directory, as git reads them: `fuzz/.gitignore`'s `target/` is `fuzz/**/target`).
fn role_skip(rel: &str, ignores: &Ignores) -> bool {
    let first = rel.split('/').next().unwrap_or("");
    if role_local_names().any(|n| n == first) {
        return true;
    }
    ignores.iter().any(|(dir, pats)| {
        let Some(rel) = rel.strip_prefix(dir.as_str()) else { return false };
        let base = rel.rsplit('/').next().unwrap_or(rel);
        pats.iter().any(|p| {
            if let Some(anch) = p.strip_prefix('/') {
                rel == anch || rel.starts_with(&format!("{anch}/"))
            } else if let Some(d) = p.strip_suffix('/') {
                rel.split('/').any(|c| c == d)
            } else if let Some(ext) = p.strip_prefix('*') {
                !ext.contains(['*', '?', '[']) && base.ends_with(ext)
            } else {
                !p.contains(['*', '?', '[']) && rel.split('/').any(|c| c == p)
            }
        })
    })
}

/// Step a2 in a role without git. jobrun copied the role's `.synced` to `.tested/<label>` when the job started, and a
/// sync refuses (BUSY) while a job runs in the role, so every file a later sync wrote has a newer modification time
/// than that copy (the sync copies by content and never preserves times, so an unchanged file is not touched). The
/// files newer than the copy, outside prose and outside what the sync never copies or the tree ignores, are what the
/// job did not test.
///
/// A removed file shows only as a newer directory, but so does an ignored build output a job or the sync added or
/// removed there (the gate's `conformance/build`, the fuzz check's `fuzz/target`, a `__pycache__` the sync deletes).
/// With the merge base's source (`base`): a newer directory counts when it lacks an entry the merge base has there
/// that was present when the job started. `gone` is what the tested record says was already absent then
/// ([`deleted_at_start`]); an entry it does not cover counts, so a record without that line errs only strict (a file
/// the branch removed before the job, in a directory a build output touched since). A file the branch added and a
/// later sync removed is not seen here, nor a removed top-level file (the root is newer after every sync, which
/// relinks `target`); `ops handback-check` compares the content trees and sees both. Without the merge base's source
/// every newer directory counts (strict).
pub(crate) fn stale_files(root: &Path, since: SystemTime, base: Option<&Path>, gone: &BTreeSet<String>) -> Vec<String> {
    let base = base.filter(|b| b.is_dir());
    let mut ignores = Ignores::new();
    read_ignores(root, "", &mut ignores);
    let mut out = Vec::new();
    let mut stack = vec![String::new()];
    while let Some(rel) = stack.pop() {
        let Ok(rd) = fs::read_dir(if rel.is_empty() { root.to_path_buf() } else { root.join(&rel) }) else { continue };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let rs = if rel.is_empty() { name } else { format!("{rel}/{name}") };
            if role_skip(&rs, &ignores) {
                continue;
            }
            let Ok(md) = fs::symlink_metadata(e.path()) else { continue };
            let newer = md.modified().is_ok_and(|m| m > since);
            if md.is_dir() {
                read_ignores(root, &rs, &mut ignores);
                if newer && !is_prose(&rs) {
                    match base {
                        Some(b) => out.extend(removed_entries(root, b, &rs, &ignores, gone)),
                        None => out.push(format!("{rs}/")),
                    }
                }
                stack.push(rs);
            } else if newer && !is_prose(&rs) {
                out.push(rs);
            }
        }
    }
    out.sort();
    out
}

/// The entries of the merge base's `dir` (outside prose and what the tree ignores) that the role's `dir` lacks and
/// that were present when the job started (not covered by `gone`, see [`absent_at_start`]).
fn removed_entries(root: &Path, base: &Path, dir: &str, ignores: &Ignores, gone: &BTreeSet<String>) -> Vec<String> {
    let Ok(rd) = fs::read_dir(base.join(dir)) else { return vec![] };
    rd.flatten()
        .map(|e| format!("{dir}/{}", e.file_name().to_string_lossy()))
        .filter(|r| !role_skip(r, ignores) && !is_prose(r) && fs::symlink_metadata(root.join(r)).is_err())
        .filter(|r| !absent_at_start(base, r, gone))
        .map(|r| format!("{r} (removed)"))
        .collect()
}

/// The job's tested record line `deleted=`: the merge base's tracked files the synced worktree lacked, tab-separated
/// (sync_role.sh: `git diff --name-only --no-renames --diff-filter=D <merge base>`; jobrun copies `.synced` to
/// `.tested/<label>` as the job starts). They were absent from what the job tested whatever the merge base is now.
/// No line (an older sync): empty, and every missing entry counts (the strict rule). Not `.changed`: it also names
/// files the branch only modified, so one modified before the job and removed after it would go unseen.
pub(crate) fn deleted_at_start(tested: &BTreeMap<String, String>) -> BTreeSet<String> {
    let Some(v) = tested.get("deleted") else { return BTreeSet::new() };
    v.split('\t').map(str::trim).filter(|p| !p.is_empty()).map(str::to_string).collect()
}

/// Whether the merge base's entry `rel` was already absent when the job started: a file (or symlink) `gone` names, or
/// a directory all of whose merge-base non-directory entries it names (one it does not name was there and is gone
/// now). A directory with no such entry is not known absent.
fn absent_at_start(base: &Path, rel: &str, gone: &BTreeSet<String>) -> bool {
    fn leaves(base: &Path, rel: &str, out: &mut Vec<String>) {
        let Ok(rd) = fs::read_dir(base.join(rel)) else { return };
        for e in rd.flatten() {
            let r = format!("{rel}/{}", e.file_name().to_string_lossy());
            if e.file_type().is_ok_and(|t| t.is_dir()) {
                leaves(base, &r, out);
            } else {
                out.push(r);
            }
        }
    }
    if gone.is_empty() {
        return false;
    }
    if !fs::symlink_metadata(base.join(rel)).is_ok_and(|m| m.is_dir()) {
        return gone.contains(rel);
    }
    let mut files = Vec::new();
    leaves(base, rel, &mut files);
    !files.is_empty() && files.iter().all(|f| gone.contains(f))
}

/// The code-health ratchet against the merge base: red once enforced (D-X.233), notes until then.
fn health_verdict(root: &Path, opts: &Opts) -> Verdict {
    let mut missing = None;
    let r = if root.join(".git").exists() {
        let mb = Command::new("git").current_dir(root).args(["merge-base", "HEAD", &opts.base]).output();
        match mb.ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()) {
            Some(mb) => crate::health_gate(root, Some(&mb), None),
            None => {
                missing = Some(format!("no merge base with {}", opts.base));
                crate::health_gate(root, None, None)
            }
        }
    } else {
        match base_src(root, opts).filter(|d| d.is_dir()) {
            Some(d) => crate::health_gate(root, None, Some(&d)),
            None => {
                missing = Some("no merge-base source (sync the role with --base, or pass --base-src)".to_string());
                crate::health_gate(root, None, None)
            }
        }
    };
    let g = match r {
        Ok(g) => g,
        Err(e) => return Verdict { level: Level::Red, lines: vec![format!("cannot measure: {}", first_lines(&e, 3))] },
    };
    let mut found = g.findings;
    if let Some(m) = missing {
        found.push(format!("{m}: only the per-site rules ran; fix: give precheck the merge base"));
    }
    if found.is_empty() {
        return Verdict::from_problems(vec![], vec![], g.notes, "no gated signal worse than the merge base");
    }
    if g.enforced {
        return Verdict::from_problems(found, vec![], g.notes, "");
    }
    let lines = found.into_iter().map(|l| format!("red from D-X.233: {l}")).chain(g.notes).collect();
    Verdict { level: Level::Note, lines }
}

/// Base-relative Comment Rule check against the merge base (red on added/changed comment violations).
fn comment_lint_verdict(root: &Path, opts: &Opts) -> Verdict {
    let r = if root.join(".git").exists() {
        let mb = Command::new("git").current_dir(root).args(["merge-base", "HEAD", &opts.base]).output();
        match mb.ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()) {
            Some(mb) => crate::comment_lint_gate(root, Some(&mb), None),
            None => {
                return Verdict {
                    level: Level::Note,
                    lines: vec![format!("no merge base with {}: skipped", opts.base)],
                };
            }
        }
    } else {
        match base_src(root, opts).filter(|d| d.is_dir()) {
            Some(d) => crate::comment_lint_gate(root, None, Some(&d)),
            None => {
                return Verdict {
                    level: Level::Note,
                    lines: vec!["no merge-base source (sync with --base or pass --base-src): skipped".into()],
                };
            }
        }
    };
    let g = match r {
        Ok(g) => g,
        Err(e) => {
            return Verdict {
                level: Level::Red,
                lines: vec![format!("cannot lint comments: {}", first_lines(&e, 3))],
            };
        }
    };
    let mut red = g.findings;
    if !red.is_empty() {
        red.push(
            "fix: rewrite flagged comments without story IDs, dates, internal refs, or process actors (CONTRIBUTING.md)"
                .into(),
        );
    }
    Verdict::from_problems(red, vec![], g.notes, format!("{} file(s) checked", g.files_checked))
}

fn jobs_verdict(root: &Path, opts: &Opts) -> Verdict {
    if opts.jobs.is_empty() {
        return Verdict { level: Level::Note, lines: vec!["no --jobs: name the labels you will put in JOBS: to check them".into()] };
    }
    let synced = read_kv(&root.join(".synced"));
    let (mut red, mut wait, mut notes) = (Vec::new(), Vec::new(), Vec::new());
    let mut typed = Vec::new();
    for lab in &opts.jobs {
        match lab.rsplit_once(':') {
            Some((h, l)) if h != opts.host => notes.push(format!("{l} on {h}: another host; `ops handback-check` judges it (or run precheck there)")),
            Some((_, l)) => typed.push(l),
            None => typed.push(lab.as_str()),
        }
    }
    let story = opts.story.clone().or_else(|| synced.get("story").cloned()).unwrap_or_default();
    let (mine, rows) = stored_jobs(&opts.logs, &story, &typed);
    for lab in &mine {
        let log_path = lab.file_in(&opts.logs, ".log");
        let log = fs::read(&log_path).map(|b| String::from_utf8_lossy(&b).into_owned());
        let Some((kind, rc)) = rows.get(lab) else {
            if log.is_ok() {
                wait.push(format!("{lab}: queued or running (a log, no jobs.tsv row): `~/bin/jobwait {lab}`; handing back now is PENDING JOBS"));
            } else {
                red.push(format!("{lab}: no job (no log, no jobs.tsv row in {}): a label is exactly the one given to ~/bin/jobrun", opts.logs.display()));
            }
            continue;
        };
        let log = log.unwrap_or_default();
        if *rc != 0 {
            red.push(format!("{lab} ended rc={rc}: {} (log {}): fix and rerun under a new label, or move it to SUPERSEDED:", log_digest(&log), log_path.display()));
            continue;
        }
        if kind == "plants" && !log.lines().any(|l| l.starts_with("plants: copy ")) {
            red.push(format!("{lab}: a plants job that did not run through `cargo xtask plants` (no `plants: copy` line)"));
        }
        if kind == "gate" && !log.lines().any(|l| l.starts_with("affected: ok")) {
            red.push(format!("{lab}: a gate job with rc 0 but no `affected: ok` verdict in its log (an `affected --list`, or a run that stopped early): read the log, rerun with `affected --run`"));
        }
        let tested_path = lab.file_in(&opts.logs.join(".tested"), "");
        let tested = read_kv(&tested_path);
        if kind == BASELINE_KIND {
            match baseline_problem(&tested) {
                None => notes.push(format!("{lab}: a baseline on the merge base ({}, clean): its content not judged", tested.get("head").map_or("?", |h| &h[..9]))),
                Some(why) => red.push(format!("{lab}: a baseline that did not run on the merge base ({why}): check the merge base out in a clean worktree, sync it with `--base`, rerun the job under a new label")),
            }
            continue;
        }
        let tree = tested.get("content_tree").cloned().unwrap_or_default();
        if tree.len() != 40 || !tree.bytes().all(|c| c.is_ascii_hexdigit()) {
            notes.push(format!("{lab}: no tested-content record ({}): not judged", tested_path.display()));
            continue;
        }
        if root.join(".git").exists() {
            match git_tested_diff(root, &tree) {
                Some(files) if !files.is_empty() => red.push(stale_msg(lab, kind, &tested, &files)),
                Some(_) => {}
                None => notes.push(format!("{lab}: tested tree {tree} not in this checkout: not judged")),
            }
            continue;
        }
        let now_tree = synced.get("content_tree").cloned().unwrap_or_default();
        if now_tree == tree {
            continue;
        }
        let since = fs::metadata(&tested_path).and_then(|m| m.modified());
        match since {
            Ok(since) => {
                let files = stale_files(root, since, base_src(root, opts).as_deref(), &deleted_at_start(&tested));
                if files.is_empty() {
                    notes.push(format!("{lab}: tested content {} differs from the role's {} only in prose since the job started (handoff/, docs/, records/, results/, *.md): counts", &tree[..9], now_tree.get(..9).unwrap_or("?")));
                } else {
                    red.push(stale_msg(lab, kind, &tested, &files));
                }
            }
            Err(e) => red.push(format!("{lab}: tested other content than the role holds and its record has no time ({e})")),
        }
    }
    Verdict::from_problems(red, wait, notes, format!("{} named jobs: ended rc 0, tested the role's content", mine.len()))
}

/// The stale line; a count, bench or check job that tested the merge base also learns how a baseline declares itself.
fn stale_msg(lab: &JobLabel, kind: &str, tested: &BTreeMap<String, String>, files: &[String]) -> String {
    let on_base = tested.get("head").is_some_and(|h| h.len() == 40 && tested.get("merge_base") == Some(h));
    let hint = if on_base && kind != "gate" && kind != "plants" {
        format!("; if it measured the merge base on purpose, run it as kind `{BASELINE_KIND}` (`~/bin/jobrun <label> {BASELINE_KIND} -- ...`)")
    } else {
        String::new()
    };
    format!("{lab} tested other content than this head ({}): it ran before your last change or on an older sync; sync your final head, rerun it under a new label and name that (or move it to SUPERSEDED:){hint}", list5(files))
}

/// Exactly the verifier's rule where git is at hand: `git diff --name-only <tree> HEAD` outside prose.
fn git_tested_diff(root: &Path, tree: &str) -> Option<Vec<String>> {
    git_code_diff(root, tree, "HEAD")
}

fn head_verdict(root: &Path, opts: &Opts) -> Verdict {
    let Some(want) = opts.head.as_deref().map(str::trim).filter(|h| h.len() >= 7) else {
        return Verdict { level: Level::Note, lines: vec!["no --head (7+ hex): give the commit you hand back to check the role holds it".into()] };
    };
    let pfx = |a: &str, b: &str| a.starts_with(b) || b.starts_with(a);
    if root.join(".git").exists() {
        let out = |args: &[&str]| Command::new("git").current_dir(root).args(args).output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
        let head = out(&["rev-parse", "HEAD"]);
        let dirty = !out(&["status", "--porcelain"]).is_empty();
        let (mut red, mut notes) = (Vec::new(), Vec::new());
        if !pfx(&head, want) {
            // The verifier's tested rule: a hand-back head that adds only prose (a hand-off note committed after
            // the last sync) is the head the checks above judged.
            match git_code_diff(root, &head, want) {
                Some(files) if files.is_empty() => notes.push(format!("HEAD is {}; {want} differs from it only in prose (handoff/, docs/, records/, results/, *.md): not judged", &head[..head.len().min(9)])),
                Some(files) => red.push(format!("HEAD is {head}, not {want}, which differs from it in {}", list5(&files))),
                None => red.push(format!("HEAD is {head}, not {want} (not in this checkout)")),
            }
        }
        if dirty {
            red.push("uncommitted changes: commit them (the hand-back head is a commit)".into());
        }
        return Verdict::from_problems(red, vec![], notes, format!("HEAD {}", &head[..head.len().min(9)]));
    }
    let s = read_kv(&root.join(".synced"));
    let head = s.get("head").cloned().unwrap_or_default();
    let mut red = Vec::new();
    if !pfx(&head, want) || head.is_empty() {
        red.push(format!("the role holds {} (synced {}), not {want}: sync your final head, then rerun the jobs it changes", if head.is_empty() { "no synced head".into() } else { head.clone() }, s.get("time").cloned().unwrap_or_default()));
    }
    if !s.get("tree").is_some_and(|t| t.ends_with("-clean")) {
        red.push("the role was synced from a worktree with uncommitted changes: commit, sync again".into());
    }
    Verdict::from_problems(red, vec![], vec![], format!("role holds {} (clean)", &head[..head.len().min(9)]))
}

fn clippy_verdict(root: &Path) -> Verdict {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let o = Command::new(&cargo).current_dir(root).args(["clippy", "--workspace", "--all-targets", "--all-features", "--", "-D", "warnings"]).output();
    match o {
        Ok(o) if o.status.success() => Verdict::ok(""),
        Ok(o) => {
            let err = String::from_utf8_lossy(&o.stderr).into_owned();
            let _ = fs::create_dir_all(root.join("target"));
            let _ = fs::write(root.join("target/precheck-clippy.log"), &err);
            let lines: Vec<&str> = err.lines().filter(|l| l.starts_with("error") || l.starts_with("warning") || l.trim_start().starts_with("-->")).take(6).collect();
            Verdict { level: Level::Red, lines: vec![lines.join(" | "), format!("fix: {}", fix("clippy"))] }
        }
        Err(e) => Verdict { level: Level::Red, lines: vec![format!("cannot run {cargo} clippy: {e}")] },
    }
}

/// The workspace's declared minimum compiler: `rust-version = "X.Y.Z"` in the root Cargo.toml, an exact release
/// (the one `msrv` builds with; `tools/deb/manifest.py lint` keeps debian/control's Build-Depends at it).
pub(crate) fn declared_min_rust(cargo_toml: &str) -> Result<String, String> {
    let v: Vec<&str> = cargo_toml.lines().filter_map(|l| l.strip_prefix("rust-version = \"")?.strip_suffix('"')).collect();
    match v.as_slice() {
        [m] if m.split('.').count() == 3 && m.split('.').all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit())) => Ok(m.to_string()),
        _ => Err(format!("Cargo.toml: rust-version {v:?}: want one exact release \"X.Y.Z\" (the minimum `msrv` builds with)")),
    }
}

/// `msrv` (RUST-VERSION-TRUE, D-X.185): `cargo check` with the declared minimum toolchain (rustup's `X.Y.Z`) of what a
/// package build compiles: the main workspace's libraries and programs (xtask among them) and the product
/// workspace (crates/Cargo.toml), in `target/msrv`. Language and library features newer than the minimum fail
/// here; code generation is the pinned compiler's, and the product flags state what differs by default
/// (`-Csymbol-mangling-version=v0`, align.rs). A host without that toolchain gets a note naming the install, not a red:
/// the check needs it installed, nothing else (cost: one check build per toolchain, then incremental).
fn msrv_verdict(root: &Path) -> Verdict {
    let min = match fs::read_to_string(root.join("Cargo.toml")).map_err(|e| format!("Cargo.toml: {e}")).and_then(|t| declared_min_rust(&t)) {
        Ok(m) => m,
        Err(e) => return Verdict { level: Level::Red, lines: vec![e, format!("fix: {}", fix("msrv"))] },
    };
    let installed = Command::new("rustup").args(["toolchain", "list"]).output().map(|o| String::from_utf8_lossy(&o.stdout).lines().any(|l| l.starts_with(&format!("{min}-")))).unwrap_or(false);
    if !installed {
        return Verdict { level: Level::Note, lines: vec![format!("not run: rustup toolchain {min} (rust-version) is not installed on this host: `rustup toolchain install {min} --profile minimal`")] };
    }
    let target = root.join("target/msrv");
    let mut err = String::new();
    for manifest in ["Cargo.toml", "crates/Cargo.toml"] {
        // `rustup run`: the toolchain's own cargo and rustc, whatever `cargo xtask` was started with (CARGO, PATH).
        let o = Command::new("rustup").current_dir(root).env("RUSTUP_AUTO_INSTALL", "0").env_remove("CARGO").env_remove("RUSTC").env_remove("RUSTUP_TOOLCHAIN").env_remove("RUSTFLAGS").env_remove("CARGO_ENCODED_RUSTFLAGS")
            .args(["run", &min, "cargo", "check", "-q", "--workspace", "--lib", "--bins", "--manifest-path", manifest, "--target-dir"]).arg(&target).output();
        match o {
            Ok(o) if o.status.success() => {}
            Ok(o) => err.push_str(&format!("{manifest}: {}\n{}", o.status, String::from_utf8_lossy(&o.stderr))),
            Err(e) => return Verdict { level: Level::Red, lines: vec![format!("cannot run rustup run {min} cargo check: {e}")] },
        }
    }
    if err.is_empty() {
        return Verdict::ok(format!("rustc {min} (rust-version) checks the workspace and the products"));
    }
    let _ = fs::create_dir_all(root.join("target"));
    let _ = fs::write(root.join("target/precheck-msrv.log"), &err);
    let lines: Vec<&str> = err.lines().filter(|l| l.starts_with("error") || l.trim_start().starts_with("-->")).take(6).collect();
    Verdict { level: Level::Red, lines: vec![format!("rustc {min} (rust-version): {}", lines.join(" | ")), format!("fix: {}", fix("msrv"))] }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// A scratch git repository: commit `base` holds `src/a.rs`; `prose` adds a file in each prose class on top;
    /// `code` changes `src/a.rs` on top of `prose`. HEAD is left at `base`.
    fn head_repo(tag: &str) -> (PathBuf, String, String, String) {
        let tmp = std::env::temp_dir().join(format!("xtask-precheck-head-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(tmp.join("src")).unwrap();
        let git = |args: &[&str]| {
            let o = Command::new("git").current_dir(&tmp).args(["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false"]).args(args).output().unwrap();
            assert!(o.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&o.stderr));
            String::from_utf8_lossy(&o.stdout).trim().to_string()
        };
        git(&["init", "-q"]);
        let commit = |msg: &str| {
            git(&["add", "-A"]);
            git(&["commit", "-q", "-m", msg]);
            git(&["rev-parse", "HEAD"])
        };
        fs::write(tmp.join("src/a.rs"), "fn a() {}\n").unwrap();
        let base = commit("base");
        for f in ["handoff/STORY.md", "handoff/reports/STORY.json", "docs/x.txt", "records/r.tsv", "results/t.tsv", "src/NOTES.md"] {
            fs::create_dir_all(tmp.join(f).parent().unwrap()).unwrap();
            fs::write(tmp.join(f), "prose\n").unwrap();
        }
        let prose = commit("prose");
        fs::write(tmp.join("src/a.rs"), "fn a() { b() }\n").unwrap();
        let code = commit("code");
        git(&["checkout", "-q", &base]);
        (tmp, base, prose, code)
    }

    #[test]
    fn a_head_that_differs_only_in_prose_is_a_note_and_code_is_red() {
        // no spec clause: PRECHECK-HEAD-PROSE. The verifier's tested rule (dispatcher.tested_diff, TESTED_EXCLUDES)
        // applied to the head: a hand-off note committed after the checks ran does not make the hand-back red.
        let (tmp, base, prose, code) = head_repo("verdict");
        let run = |want: &str| head_verdict(&tmp, &Opts { head: Some(want.into()), ..Default::default() });
        let v = run(&base);
        assert_eq!(v.level, Level::Ok, "{:?}", v.lines);
        let v = run(&prose);
        assert_eq!(v.level, Level::Note, "{:?}", v.lines);
        assert!(v.lines[0].contains("only in prose") && v.lines[0].contains("not judged"), "{:?}", v.lines);
        let v = run(&prose[..9]);
        assert_eq!(v.level, Level::Note, "an abbreviated hand-back head: {:?}", v.lines);
        let v = run(&code);
        assert_eq!(v.level, Level::Red, "{:?}", v.lines);
        assert!(v.lines[0].contains("src/a.rs") && !v.lines[0].contains("handoff/"), "names the code file only: {:?}", v.lines);
        let v = run("0123456789abcdef0123456789abcdef01234567");
        assert_eq!(v.level, Level::Red, "a head git does not know: {:?}", v.lines);
        fs::write(tmp.join("src/new.rs"), "x").unwrap();
        let v = run(&prose);
        assert_eq!(v.level, Level::Red, "uncommitted changes stay red: {:?}", v.lines);
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn the_head_check_and_the_tested_check_share_one_prose_rule() {
        // no spec clause: one definition of TESTED_EXCLUDES. git_code_diff (head and tested checks, through git)
        // excludes exactly the paths is_prose (the role's mtime form) names, so the three cannot drift apart.
        let (tmp, base, _, code) = head_repo("rule");
        let all: Vec<String> = Command::new("git").current_dir(&tmp).args(["diff", "--name-only", &base, &code]).output().map(|o| String::from_utf8_lossy(&o.stdout).lines().map(str::to_string).collect()).unwrap();
        assert_eq!(all.len(), 7, "{all:?}");
        let want: Vec<String> = all.iter().filter(|p| !is_prose(p)).cloned().collect();
        assert_eq!(git_code_diff(&tmp, &base, &code).unwrap(), want);
        assert_eq!(want, ["src/a.rs"]);
        assert_eq!(prose_pathspecs(), [":!handoff/", ":!docs/", ":!records/", ":!results/", ":!*.md"], "the verifier's TESTED_EXCLUDES");
        let tree = Command::new("git").current_dir(&tmp).args(["rev-parse", &format!("{code}^{{tree}}")]).output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap();
        assert_eq!(git_tested_diff(&tmp, &tree).unwrap(), want, "the tested check reads the same rule");
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn the_declared_minimum_compiler_is_one_exact_release() {
        // no spec clause: RUST-VERSION-TRUE (D-X.185). `msrv` builds with the toolchain rust-version names, so a
        // bare "X.Y" (no such rustup toolchain to match), a second declaration or none is red, never a guess.
        assert_eq!(declared_min_rust("[workspace.package]\nrust-version = \"1.96.1\"\n").as_deref(), Ok("1.96.1"));
        for bad in ["rust-version = \"1.96\"\n", "edition = \"2024\"\n", "rust-version = \"1.96.1\"\nrust-version = \"1.99.1\"\n", "rust-version = \"1.96.x\"\n"] {
            assert!(declared_min_rust(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn the_sync_files_are_not_role_content() {
        // no spec clause: AFFECTED-LAYOUT-ROWS-2. Every sync writes `.changed.abi` (#8697) beside `.changed.xtask`;
        // read as content, it made every job look like it tested an older tree once the next sync rewrote it.
        // XTASK-ROLE-SKIP-ISSUED: `.issued` too, rewritten by every sync (HEAP-PARK-RELEASE-5 and -6 read red).
        for f in [".synced", ".released", ".issued", ".changed", ".changed.hdr", ".changed.xtask", ".changed.abi", "target/debug/x"] {
            assert!(role_skip(f, &Vec::new()), "{f}");
        }
        for f in ["crates/abi/src/layout.rs", ".changed.abi.rs", "xtask/.changed.abi", ".issued.new", "src/.issued"] {
            assert!(!role_skip(f, &Vec::new()), "{f}");
        }
    }

    #[test]
    fn train_owned_view_change_is_a_note_with_the_restore_command() {
        // no spec clause: CI's train-owned rule (ci.train_owned_changes); the dispatcher restores the view, so this
        // is a note giving the exact restore command and what to edit instead. Uses the repo's records/views.toml, so
        // a change to the view schema shows here.
        let tmp = std::env::temp_dir().join(format!("xtask-precheck-train-owned-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(tmp.join("records")).unwrap();
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let views = fs::read_to_string(repo.join("records/views.toml")).unwrap();
        fs::write(tmp.join("records/views.toml"), &views).unwrap();
        let (h, compat, diffs, index) = ("plan/07-decisions/00-overview-and-cross-cutting.md", "docs/compat-flags.md", "docs/differences-from-glibc.md", "docs/saturation-register.md");
        let changes = |files: &[&str], same: &[&str]| Changes {
            files: files.iter().map(|f| f.to_string()).collect(),
            same_as_base: same.iter().map(|f| f.to_string()).collect(),
            merge_base: Some("0123abcd".into()),
            ..Changes::default()
        };
        let health = "validation/code-health.tsv";
        let v = train_owned_verdict(&tmp, &changes(&[h, "crates/math/KERNELS.md", diffs, "xtask/src/main.rs", health], &[diffs]));
        assert_eq!(v.level, Level::Note, "a changed view is a note, never red: {:?}", v.lines);
        assert_eq!(v.lines.len(), 3, "one note per changed view; a restored one is not named: {:?}", v.lines);
        assert!(v.lines[2].contains(&format!("`git checkout 0123abcd -- {health}`")) && v.lines[2].ends_with("edit the code it measures (`cargo xtask health --tsv <file>` renders it; the train regenerates it at each landing)"), "{:?}", v.lines);
        let l = &v.lines[0];
        assert!(l.contains(&format!("`git checkout 0123abcd -- {h}`; to change it, edit its decision records in records/decisions/ (view h;")), "{l}");
        assert!(l.contains("`ops reserve --story <story> <D-H or D-T>`, then `cargo xtask records new decision <id>`)"), "{l}");
        assert!(l.ends_with(" and its prose in records/views/h.head.md, records/views/h.tail.md"), "{l}");
        assert!(v.lines[1].contains("`git checkout 0123abcd -- crates/math/KERNELS.md`") && v.lines[1].contains("kernel-index"), "{:?}", v.lines);
        let v = train_owned_verdict(&tmp, &changes(&[compat, diffs, index], &[]));
        assert!(v.lines[0].contains("edit its compat records in records/compat/ (view compat-flags; a new one: reserve its id with `ops reserve --story <story> COMPAT`, then `cargo xtask records new compat <id>`) and its prose in records/views/compat-flags.head.md, records/views/compat-flags.tail.md"), "{:?}", v.lines);
        assert!(v.lines[1].ends_with("edit its fragments in docs/differences.d/ (one per row) and its prose in docs/differences.d/layout.md"), "{:?}", v.lines);
        assert!(v.lines[2].contains("edit the `## <n>. <title>` heading in the head file of each section view in docs/saturation/"), "{:?}", v.lines);
        let v = train_owned_verdict(&tmp, &changes(&["xtask/src/main.rs", "records/decisions/D-1.1.toml"], &[]));
        assert_eq!(v.level, Level::Ok, "a branch that changes no view gets nothing: {:?}", v.lines);
        let unknown = Changes { files: vec![h.into()], ..Changes::default() };
        let v = train_owned_verdict(&tmp, &unknown);
        assert!(v.lines[0].contains(&format!("`git checkout $(git merge-base HEAD origin/next) -- {h}`")), "{:?}", v.lines);
        fs::write(tmp.join("records/views.toml"), format!("{views}\n[[view]]\nbogus = 1\npath = \"x.md\"\n")).unwrap();
        let v = train_owned_verdict(&tmp, &changes(&[h], &[]));
        assert!(v.lines[0].ends_with("edit its records under records/ (a new one: `ops reserve --story <story> <series>`, then `cargo xtask records new <kind> <id>`)"), "a views.toml that does not load: {:?}", v.lines);

        // The merge base as precheck finds it: from git, and from a role's .synced.
        let g = tmp.join("g");
        fs::create_dir_all(g.join("records")).unwrap();
        fs::create_dir_all(g.join("plan/07-decisions")).unwrap();
        fs::write(g.join("records/views.toml"), &views).unwrap();
        fs::write(g.join(h), "old\n").unwrap();
        let git = |args: &[&str]| {
            let o = Command::new("git").current_dir(&g).args(["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false"]).args(args).output().unwrap();
            assert!(o.status.success(), "git {args:?}");
            String::from_utf8_lossy(&o.stdout).trim().to_string()
        };
        git(&["init", "-q"]);
        git(&["add", "."]);
        git(&["commit", "-qm", "base"]);
        let sha = git(&["rev-parse", "HEAD"]);
        fs::write(g.join(h), "new\n").unwrap();
        let c = Changes::find(&g, &Opts { base: "HEAD".into(), ..Opts::default() }).unwrap();
        let v = train_owned_verdict(&g, &c);
        assert!(v.lines[0].contains(&format!("`git checkout {sha} -- {h}`")), "merge base from git: {:?}", v.lines);
        let r = tmp.join("r");
        fs::create_dir_all(r.join("records")).unwrap();
        fs::write(r.join("records/views.toml"), &views).unwrap();
        fs::write(r.join(".changed"), format!("{h}\n")).unwrap();
        fs::write(r.join(".synced"), "story=X\nmerge_base=feedbeef\n").unwrap();
        let c = Changes::find(&r, &Opts { base_src: Some(tmp.join("absent")), ..Opts::default() }).unwrap();
        let v = train_owned_verdict(&r, &c);
        assert!(v.lines[0].contains(&format!("`git checkout feedbeef -- {h}`")), "merge base from the role's .synced: {:?}", v.lines);
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn slice_contract_names_a_slice_change_to_the_shared_generator() {
        // no spec clause: the header slice contract (plan/headers.md 4.1).
        let files = ["xtask/src/headers/aggregates.rs", "xtask/src/headers/slices/s09.rs", "headers/stdio.h.in", "spec/tools/header_check.py", "xtask/src/headers.rs", "spec/tools/header_checks/s09.py"];
        let c = Changes { files: files.iter().map(|f| f.to_string()).collect(), same_as_base: ["xtask/src/headers.rs".to_string()].into(), ..Changes::default() };
        let (p, n) = slice_contract_problems("SL-HEADERS-S08-5", &c, &[]);
        assert_eq!(p.len(), 2, "{p:?}");
        assert!(n.is_empty(), "{n:?}");
        assert_eq!(p[0], "RULING NEEDED: header slice SL-HEADERS-S08-5 changes the shared header generator: xtask/src/headers/aggregates.rs, spec/tools/header_check.py");
        assert!(slice_contract_problems("HEADERS-GEN-COMPLETE", &c, &[]).0.is_empty(), "a generator story may change it");
        let data = Changes { files: vec!["xtask/src/headers/slices/s09.rs".into(), "headers/slices/s09.tsv".into(), "spec/tools/header_checks/s09.py".into()], ..Changes::default() };
        assert!(slice_contract_problems("sl-headers-s09-4", &data, &[]).0.is_empty(), "a slice's data is its own");
    }

    #[test]
    fn slice_contract_carries_an_accepted_ruling_to_the_chains_continuations() {
        // no spec clause: the header slice contract (plan/headers.md 4.1), SLICE-CONTRACT-CARRY.
        let text = "# comment\nchain\tfile\truling\nSL-HEADERS-UNSHIPPED-REST\txtask/src/headers.rs\towner 12-10 (#8536)\nSL-HEADERS-UNSHIPPED-REST\txtask/src/headers/aggregates.rs\tTBD\nSL-HEADERS-S08\tspec/tools/header_check.py\towner 12-01\n";
        let files = ["xtask/src/headers.rs", "spec/tools/header_check.py", "headers/aio.h.in"];
        let c = Changes { files: files.iter().map(|f| f.to_string()).collect(), ..Changes::default() };
        let r = generator_rulings(text, &c);
        assert_eq!(r.len(), 2, "a placeholder ruling does not count: {r:?}");
        // the ruled file is a note for every continuation of the chain; a file the ruling does not name stays red
        for story in ["SL-HEADERS-UNSHIPPED-REST", "SL-HEADERS-UNSHIPPED-REST-3", "sl-headers-unshipped-rest-4"] {
            let (red, notes) = slice_contract_problems(story, &c, &r);
            assert_eq!(red.len(), 2, "{story}: {red:?}");
            assert!(red[0].ends_with("changes the shared header generator: spec/tools/header_check.py"), "{story}: {}", red[0]);
            assert_eq!(notes.len(), 1, "{story}: {notes:?}");
            assert!(notes[0].contains("xtask/src/headers.rs") && notes[0].contains("chain SL-HEADERS-UNSHIPPED-REST (owner 12-10 (#8536)"), "{}", notes[0]);
        }
        let only_ruled = Changes { files: vec!["xtask/src/headers.rs".into(), "headers/aio.h.in".into()], ..Changes::default() };
        let (red, notes) = slice_contract_problems("SL-HEADERS-UNSHIPPED-REST-4", &only_ruled, &r);
        assert!(red.is_empty() && notes.len() == 1, "{red:?} {notes:?}");
        // a ruling carries to its own chain only: another chain, or a story whose id merely shares the prefix
        for story in ["SL-HEADERS-S09-2", "SL-HEADERS-UNSHIPPED-REST-X", "SL-HEADERS-UNSHIPPED-RESTORE", "SL-HEADERS-UNSHIPPED-REST-"] {
            let (red, notes) = slice_contract_problems(story, &only_ruled, &r);
            assert_eq!((red.len(), notes.len()), (2, 0), "{story}: {red:?} {notes:?}");
        }
        assert!(slice_contract_problems("SL-HEADERS-S08-2", &c, &r).1.len() == 1, "S08's own ruling carries");
        // a ruling row the branch adds itself does not count
        let added = Changes { added: [(GENERATOR_RULINGS.to_string(), vec!["SL-HEADERS-UNSHIPPED-REST\txtask/src/headers.rs\towner 12-10 (#8536)".to_string()])].into(), files: c.files.clone(), ..Changes::default() };
        let r2 = generator_rulings(text, &added);
        assert!(r2.iter().all(|x| x.file != "xtask/src/headers.rs"), "{r2:?}");
        assert_eq!(slice_contract_problems("SL-HEADERS-UNSHIPPED-REST-4", &only_ruled, &r2).0.len(), 2);
    }

    #[test]
    fn placeholder_pattern_is_cis() {
        // no spec clause: CI's PLACEHOLDER_RE (built from parts: CI's own check reads this file's lines)
        let n = "NEW";
        for hit in [format!("| COMPAT-{n} |"), format!("id = \"D-{n}\""), format!("SR-{n}"), format!("(D-{n})")] {
            assert!(has_placeholder(&hit), "{hit}");
        }
        for miss in [format!("XD-{n}"), format!("COMPAT-{n}S"), format!("D-{n}ER"), "COMPAT-12".into(), format!("ID-{n}"), n.into()] {
            assert!(!has_placeholder(&miss), "{miss}");
        }
        assert!(docs_unassigned_id("| x | COMPAT-pending |") && docs_unassigned_id("id assigned when it lands"));
        assert!(!docs_unassigned_id("| x | COMPAT-12 |"));
    }

    #[test]
    fn unassigned_id_in_a_differences_fragment_is_red() {
        // no spec clause: D-X.194. A differences row is written as a fragment, so the rule for an added docs line that
        // names an id as pending applies there as it does to the rendered document; other docs stay out of it.
        let added = |f: &str| Changes { files: vec![f.into()], added: [(f.to_string(), vec!["decision: COMPAT-pending".to_string()])].into(), ..Changes::default() };
        let opts = Opts::default();
        let red = placeholder_verdict(&added("docs/differences.d/behaviour/x.md"), &opts);
        assert!(red.level == Level::Red && red.lines.iter().any(|r| r.contains("unassigned id docs/differences.d/behaviour/x.md")), "{red:?}");
        assert!(placeholder_verdict(&added(&format!("docs/{}.md", "made-up-other-doc")), &opts).level != Level::Red, "other docs stay out of it");
    }

    /// One role and its host's logs for [`jobs_verdict`]: each job is (label, kind, log text, tested record); the
    /// role's `.synced` holds content tree `c..c` on merge base `b..b`, and its `src/a.rs` was written after the jobs
    /// started, so a job that tested other content is stale.
    fn jobs_case(story: &str, jobs: &[(&str, &str, &str, String)]) -> Verdict {
        let typed: Vec<String> = jobs.iter().map(|j| j.0.to_string()).collect();
        jobs_case_typed(story, jobs, &typed)
    }

    /// [`jobs_case`] with the labels precheck is given (`--jobs`) apart from the labels the jobs are stored under.
    fn jobs_case_typed(story: &str, jobs: &[(&str, &str, &str, String)], typed: &[String]) -> Verdict {
        let tmp = std::env::temp_dir().join(format!("xtask-precheck-jobs-{}-{:?}", std::process::id(), std::thread::current().id()));
        let _ = fs::remove_dir_all(&tmp);
        let (role, logs) = (tmp.join("role"), tmp.join("logs"));
        fs::create_dir_all(role.join("src")).unwrap();
        fs::create_dir_all(logs.join(".tested")).unwrap();
        let (b, c) = ("b".repeat(40), "c".repeat(40));
        fs::write(role.join(".synced"), format!("tree={}-clean\nhead={}\nmerge_base={b}\nstory={story}\ncontent_tree={c}\n", "1".repeat(40), "1".repeat(40))).unwrap();
        fs::write(role.join("src/a.rs"), "// a\n").unwrap();
        let mut tsv = String::new();
        for (lab, kind, log, tested) in jobs {
            tsv.push_str(&format!("{lab}\t{kind}\t2026-12-11T00:00:00Z\t2026-12-11T00:10:00Z\t0\t600\t600\t0\tprocio:cgroup\tfixturehost\n"));
            fs::write(logs.join(format!("{lab}.log")), log).unwrap();
            fs::write(logs.join(".tested").join(lab), tested).unwrap();
        }
        fs::write(logs.join("jobs.tsv"), tsv).unwrap();
        let now = SystemTime::now();
        set_all(&tmp, now - Duration::from_secs(3 * 3600));
        set_all(&logs.join(".tested"), now - Duration::from_secs(2 * 3600));
        fs::File::open(role.join("src/a.rs")).unwrap().set_modified(now - Duration::from_secs(3600)).unwrap();
        let opts = Opts {
            jobs: typed.to_vec(),
            logs,
            host: "fixturehost".into(),
            story: Some(story.into()),
            ..Opts::default()
        };
        let v = jobs_verdict(&role, &opts);
        let _ = fs::remove_dir_all(&tmp);
        v
    }

    #[test]
    fn jobs_are_judged_by_their_recorded_kind_not_their_label() {
        // no spec clause: precheck jobs check (D-X.239). A label is a name: the kind jobrun recorded and the job's
        // tested record decide. A continuation naming its parent's gate (the parent id holds "plants") is a gate; a
        // plants job whatever its label must have run through the tool, and passes when it did; only kind
        // `baseline` skips the content check, and only on a clean sync of the merge base; any other kind that tested
        // the merge base (a label saying "before", a count meant to measure the change) is stale.
        let (b, c, d, h) = ("b".repeat(40), "c".repeat(40), "d".repeat(40), "2".repeat(40));
        let rec = |head: &str, clean: &str, tree: &str| format!("tree={head}-{clean}\nhead={head}\nmerge_base={b}\ncontent_tree={tree}\n");
        let gate_ok = "affected: ok (1 suites, 3 passed)\n";
        let jobs = [
            ("plants-timeout-pressure-gate3", "gate", gate_ok, rec(&h, "clean", &c)),
            ("plants-timeout-pressure-2-probe", "check", "ok\n", rec(&h, "clean", &c)),
            ("plants-timeout-pressure-2-run", "plants", "plants: copied by hand\n", rec(&h, "clean", &c)),
            ("plants-timeout-pressure-2-tool", "plants", "plants: copy /dev/shm/x/warm\nplants: 1 CAUGHT\n", rec(&h, "clean", &c)),
            ("plants-timeout-pressure-2-counts-ref", "baseline", "ok\n", rec(&b, "clean", &d)),
            ("plants-timeout-pressure-2-counts-before", "count", "ok\n", rec(&h, "clean", &d)),
            ("plants-timeout-pressure-2-counts-after", "count", "ok\n", rec(&b, "clean", &d)),
            ("plants-timeout-pressure-2-gate-base", "gate", gate_ok, rec(&b, "clean", &d)),
            ("plants-timeout-pressure-2-base-dirty", "baseline", "ok\n", rec(&b, "dirty", &d)),
            ("plants-timeout-pressure-2-base-head", "baseline", "ok\n", rec(&h, "clean", &d)),
            ("plants-timeout-pressure-2-base-nobase", "baseline", "ok\n", format!("tree={b}-clean\nhead={b}\ncontent_tree={d}\n")),
        ];
        let v = jobs_case("PLANTS-TIMEOUT-PRESSURE-2", &jobs);
        assert_eq!(v.level, Level::Red, "{:?}", v.lines);
        let named = |lab: &str| v.lines.iter().filter(|l| l.contains(&format!("{lab}:")) || l.contains(&format!("{lab} "))).cloned().collect::<Vec<_>>();
        for ok in ["plants-timeout-pressure-gate3", "plants-timeout-pressure-2-probe", "plants-timeout-pressure-2-tool"] {
            assert!(named(ok).is_empty(), "{ok} passes as its kind: {:?}", named(ok));
        }
        assert!(v.lines.iter().any(|l| l.contains("plants-timeout-pressure-2-run: a plants job that did not run through")), "{:?}", v.lines);
        let base = named("plants-timeout-pressure-2-counts-ref");
        assert!(base.len() == 1 && base[0].contains("a baseline on the merge base") && base[0].contains("its content not judged"), "a baseline on the merge base is not judged: {base:?}");
        for stale in ["plants-timeout-pressure-2-counts-before", "plants-timeout-pressure-2-counts-after", "plants-timeout-pressure-2-gate-base"] {
            let l = named(stale);
            assert!(l.len() == 1 && l[0].contains("tested other content than this head") && l[0].contains("src/a.rs"), "{stale} is stale: {l:?}");
        }
        let after = named("plants-timeout-pressure-2-counts-after");
        assert!(after[0].contains("run it as kind `baseline`"), "a count on the merge base learns the baseline kind: {after:?}");
        assert!(!named("plants-timeout-pressure-2-gate-base")[0].contains("kind `baseline`"), "a gate is never pointed at the baseline kind");
        for (bad, why) in [("plants-timeout-pressure-2-base-dirty", "dirty worktree"), ("plants-timeout-pressure-2-base-head", "the merge base is bbbbbbbbb"), ("plants-timeout-pressure-2-base-nobase", "synced without --base")] {
            let l = named(bad);
            assert!(l.len() == 1 && l[0].contains("a baseline that did not run on the merge base") && l[0].contains(why) && l[0].contains("sync it with `--base`"), "{bad} is a baseline off the merge base ({why}): {l:?}");
        }
    }

    #[test]
    fn a_short_label_finds_the_job_jobrun_stored_under_the_story_prefix() {
        // no spec clause: precheck jobs check (PRECHECK-JOBLABEL). jobrun stores `tgc-cost3-gate-2` run in a role of
        // story TIME-GETTIMEOFDAY-COST as `time-gettimeofday-cost-tgc-cost3-gate-2` (~/bin/joblabel); the short label,
        // the full one and a host-qualified one all find that green job; a label with no job anywhere stays red.
        let c = "c".repeat(40);
        let (h, b) = ("2".repeat(40), "b".repeat(40));
        let rec = format!("tree={h}-clean\nhead={h}\nmerge_base={b}\ncontent_tree={c}\n");
        let jobs = [("time-gettimeofday-cost-tgc-cost3-gate-2", "gate", "affected: ok (1 suites, 3 passed)\n", rec)];
        let full = "time-gettimeofday-cost-tgc-cost3-gate-2";
        for typed in ["tgc-cost3-gate-2", "TGC-cost3-gate-2", full, "fixturehost:tgc-cost3-gate-2"] {
            let v = jobs_case_typed("TIME-GETTIMEOFDAY-COST", &jobs, &[typed.to_string()]);
            assert_eq!(v.level, Level::Ok, "{typed} finds the stored job: {:?}", v.lines);
        }
        let v = jobs_case_typed("TIME-GETTIMEOFDAY-COST", &jobs, &["tgc-cost3-gate-3".to_string()]);
        assert_eq!(v.level, Level::Red, "{:?}", v.lines);
        let none = "time-gettimeofday-cost-tgc-cost3-gate-3: no job (no log, no jobs.tsv row in ";
        assert!(v.lines.iter().any(|l| l.contains(none)), "{:?}", v.lines);
    }

    #[test]
    fn the_stored_label_is_joblabels_rule() {
        // no spec clause: PRECHECK-JOBLABEL. JobLabel::stored is ~/bin/joblabel --story's rule: pinned to fixed cases,
        // and to the installed helper's output when it is installed beside jobrun.
        let cases = [
            ("TIME-GETTIMEOFDAY-COST", "tgc-cost3-gate-2", "time-gettimeofday-cost-tgc-cost3-gate-2"),
            ("TIME-GETTIMEOFDAY-COST", "time-gettimeofday-cost-gate", "time-gettimeofday-cost-gate"),
            ("TIME-GETTIMEOFDAY-COST", "TIME-GETTIMEOFDAY-COST", "time-gettimeofday-cost"),
            ("TIME-GETTIMEOFDAY-COST", "time-gettimeofday-cost.plants", "time-gettimeofday-cost.plants"),
            ("TIME-GETTIMEOFDAY-COST", "time-gettimeofday-cost_x", "time-gettimeofday-cost_x"),
            ("TIME-GETTIMEOFDAY-COST", "time-gettimeofday-costly", "time-gettimeofday-cost-time-gettimeofday-costly"),
            ("PLANTS-TIMEOUT-PRESSURE-2", "plants-timeout-gate3", "plants-timeout-pressure-2-plants-timeout-gate3"),
            ("ci", "Instr-Gate", "instr-gate"),
            ("", "a-gate", "a-gate"),
        ];
        for (story, typed, want) in cases {
            assert_eq!(JobLabel::stored(story, typed).to_string(), want, "{story} {typed}");
        }
        let helper = std::env::var_os("HOME").map(|h| Path::new(&h).join("bin/joblabel")).filter(|p| p.is_file());
        let Some(helper) = helper else {
            println!("SKIPPED joblabel-pin: no ~/bin/joblabel on this host (the fixed cases above still ran)");
            return;
        };
        for (story, typed, want) in cases.iter().filter(|c| !c.0.is_empty()) {
            let o = Command::new(&helper).args(["--story", story, typed]).output().expect("run ~/bin/joblabel");
            assert!(o.status.success(), "{story} {typed}: {o:?}");
            assert_eq!(String::from_utf8_lossy(&o.stdout).trim(), *want, "the installed joblabel: {story} {typed}");
        }
    }

    #[test]
    fn jobs_list_drops_remarks() {
        // no spec clause: the JOBS: line's remarks in parentheses
        assert_eq!(split_jobs("a-gate, b-plants (all caught), otherhost:c"), ["a-gate", "b-plants", "otherhost:c"]);
    }

    #[test]
    fn skip_of_the_merged_checks_is_a_hand_back_precheck() {
        // no spec clause: XTASK-PRECHECK-SKIP-ASM-AFFECTED. `--skip static,clippy` (what `ops handback-check` runs on
        // the merged head) names what it skipped and why and is not partial; any other skip, or `--only`, is partial.
        let args = |a: &[&str]| parse_args(&a.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        let merged = args(&["--skip", "static,clippy"]).unwrap();
        assert_eq!(partial_note(&merged), " (skipped: clippy, static; `ops handback-check` runs them on the head merged with next)");
        assert!(!wanted(&merged, "static") && !wanted(&merged, "clippy") && wanted(&merged, "jobs") && wanted(&merged, "stubs"));
        let more = args(&["--skip", "clippy,jobs"]).unwrap();
        assert_eq!(partial_note(&more), " (partial: --skip clippy, jobs; not a hand-back precheck)");
        let cheap = args(&["--skip", "cheap"]).unwrap();
        assert!(!wanted(&cheap, "stubs") && wanted(&cheap, "static"));
        assert_eq!(partial_note(&args(&["--only", "jobs"]).unwrap()), " (partial: --only; not a hand-back precheck)");
        assert_eq!(partial_note(&args(&[]).unwrap()), "");
        assert!(args(&["--skip", "nosuch"]).unwrap_err().contains("--skip: unknown check `nosuch`"));
        assert!(args(&["--skip", "static", "--only", "jobs"]).is_err());
    }

    fn copy_dir(from: &Path, to: &Path) {
        fs::create_dir_all(to).unwrap();
        for e in fs::read_dir(from).unwrap().flatten() {
            let t = to.join(e.file_name());
            if e.file_type().unwrap().is_dir() {
                copy_dir(&e.path(), &t);
            } else {
                fs::copy(e.path(), &t).unwrap();
            }
        }
    }

    fn set_all(dir: &Path, t: SystemTime) {
        for e in fs::read_dir(dir).unwrap().flatten() {
            if e.file_type().unwrap().is_dir() {
                set_all(&e.path(), t);
            }
            fs::File::open(e.path()).unwrap().set_modified(t).unwrap();
        }
    }

    /// The fixture `xtask/tests/fixtures/precheck/` laid out as a role and its host's logs: `role/` plus `synced` and
    /// `changed` (the role's `.synced` and `.changed`), `base/` (the merge base's source), `logs/` with `tested/` as
    /// `.tested/`, `jobs` (the JOBS: list), `head`; `newer` lists the role paths a later sync wrote (their time is set
    /// after the jobs started, every other time before).
    fn fixture_run(fixture: &Path) -> Vec<(String, f64, Verdict)> {
        fixture_run_with(fixture, &|_| {}, &[])
    }

    /// [`fixture_run`] with `edit` applied to the copy (its root holds `role/`, `logs/` and `base/`) and `newer`
    /// role paths written after the jobs' tested records.
    fn fixture_run_with(fixture: &Path, edit: &dyn Fn(&Path), newer: &[&str]) -> Vec<(String, f64, Verdict)> {
        let tmp = std::env::temp_dir().join(format!("xtask-precheck-fixture-{}-{:?}", std::process::id(), std::thread::current().id()));
        let _ = fs::remove_dir_all(&tmp);
        let (role, logs, base) = (tmp.join("role"), tmp.join("logs"), tmp.join("base"));
        copy_dir(&fixture.join("role"), &role);
        copy_dir(&fixture.join("base"), &base);
        copy_dir(&fixture.join("logs"), &logs);
        fs::rename(logs.join("tested"), logs.join(".tested")).unwrap();
        fs::copy(fixture.join("synced"), role.join(".synced")).unwrap();
        fs::copy(fixture.join("changed"), role.join(".changed")).unwrap();
        // The fixture writes a placeholder as `{{NEW}}` (CI's placeholder check reads the tree's own lines).
        let mut files = Vec::new();
        walk_files(&role, &mut files);
        for f in files {
            let t = fs::read_to_string(&f).unwrap();
            if t.contains("{{NEW}}") {
                fs::write(&f, t.replace("{{NEW}}", "NEW")).unwrap();
            }
        }
        edit(&tmp);
        let now = SystemTime::now();
        let (t0, t1, t2) = (now - Duration::from_secs(3 * 3600), now - Duration::from_secs(2 * 3600), now - Duration::from_secs(3600));
        set_all(&tmp, t0);
        set_all(&logs.join(".tested"), t1);
        let listed = fs::read_to_string(fixture.join("newer")).unwrap();
        for p in listed.lines().map(str::trim).filter(|l| !l.is_empty()).chain(newer.iter().copied()) {
            fs::File::open(role.join(p)).unwrap().set_modified(t2).unwrap();
        }
        let opts = Opts {
            jobs: split_jobs(&fs::read_to_string(fixture.join("jobs")).unwrap()),
            head: Some(fs::read_to_string(fixture.join("head")).unwrap().trim().to_string()),
            only: Some(["placeholders", "train-owned", "jobs", "head"].iter().map(|s| s.to_string()).collect()),
            base: "origin/next".into(),
            logs,
            base_src: Some(base),
            host: "fixturehost".into(),
            story: None,
            skip: BTreeSet::new(),
        };
        let r = run_checks(&role, &opts);
        let _ = fs::remove_dir_all(&tmp);
        r
    }

    /// The six red classes of the hand-back (HANDBACK-INLOOP-CHECKS): the fixture is a hand-back that passes every
    /// one (two jobs ended rc 0 on the content the role holds, with a prose-only commit since; a pending record; a
    /// handoff naming a placeholder), so this test is green; each plant in handoff/HANDBACK-INLOOP-CHECKS-plants.txt
    /// puts one class into the fixture and the verdict names it.
    #[test]
    fn precheck_fixture_hand_back_is_green() {
        // no spec clause: the ops hand-back check's rules (ops/handback.py steps a, a2, b; ci.py placeholders)
        let fx = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/precheck");
        let r = fixture_run(&fx);
        let lines: Vec<String> = r.iter().flat_map(|(n, _, v)| v.lines.iter().map(move |l| format!("{n} {:?}: {l}", v.level))).collect();
        println!("{}", lines.join("\n"));
        let bad: Vec<&String> = lines.iter().filter(|l| l.contains(" Red: ") || l.contains(" Wait: ")).collect();
        assert!(bad.is_empty(), "precheck fixture not green:\n{}", bad.iter().map(|s| s.as_str()).collect::<Vec<_>>().join("\n"));
        assert_eq!(r.len(), 4, "placeholders, train-owned, jobs, head");
        assert!(lines.iter().any(|l| l.contains("pending record records/pending/")), "the pending record is a note");
        assert!(lines.iter().any(|l| l.contains("only in prose since")), "the prose-only commit after the jobs is told apart");
    }

    #[test]
    fn stubs_rewrite_is_red_even_when_stubs_passes() {
        // no spec clause: HANDBACK-INLOOP-CHECKS. The FULL gate runs `stubs` first and tests what it writes, so a
        // stub file or spec/clauses.tsv it rewrites (same length, other text included) is a red with its fix.
        let tmp = std::env::temp_dir().join(format!("xtask-precheck-stubs-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(tmp.join("spec")).unwrap();
        fs::create_dir_all(tmp.join("crates/k/tests")).unwrap();
        fs::write(tmp.join("spec/clauses.tsv"), "id\ttext\n").unwrap();
        fs::write(tmp.join("crates/k/tests/s07_x_clauses.rs"), "// a\n").unwrap();
        let before = stubs_snapshot(&tmp);
        assert!(changed_paths(&before, &stubs_snapshot(&tmp)).is_empty(), "nothing written");
        fs::write(tmp.join("crates/k/tests/s07_x_clauses.rs"), "// b\n").unwrap();
        let rewrote = changed_paths(&before, &stubs_snapshot(&tmp));
        assert_eq!(rewrote, ["crates/k/tests/s07_x_clauses.rs"], "same length, other text");
        let _ = fs::remove_dir_all(&tmp);
        let v = step_verdict("stubs", Ok(()), &rewrote);
        assert!(v.level == Level::Red && v.lines.iter().any(|l| l.contains("stubs rewrote crates/k/tests/s07_x_clauses.rs")) && v.lines.iter().any(|l| l.contains("run `cargo xtask stubs`")), "{:?}", v.lines);
        assert_eq!(step_verdict("stubs", Ok(()), &[]).level, Level::Ok);
        let v = step_verdict("abi-gen-check", Err("stale".into()), &[]);
        assert!(v.level == Level::Red && v.lines.iter().any(|l| l.contains("headers-gen")), "{:?}", v.lines);
    }

    /// One fixture edit: `from` must occur exactly once in `rel` (under the copy's root).
    fn edit_once(root: &Path, rel: &str, from: &str, to: &str) {
        let p = root.join(rel);
        let t = fs::read_to_string(&p).unwrap();
        assert_eq!(t.matches(from).count(), 1, "{rel}: `{from}`");
        fs::write(&p, t.replacen(from, to, 1)).unwrap();
    }

    #[test]
    fn precheck_fixture_names_each_red_class() {
        // no spec clause: HANDBACK-INLOOP-CHECKS. Each red class of the hand-back put into the green fixture is named
        // by its check (ops/handback.py steps a, a2, b): a named job still queued (WAIT), a failed job, a job that
        // tested older code, a gate log without its verdict, a plants job outside `cargo xtask plants`, a placeholder
        // id in a docs row. (The sixth class, a FULL-tier `stubs` red, needs the real tree: the plants file has it.)
        let fx = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/precheck");
        let placeholder = format!("COMPAT-{}", "NEW");
        type Case<'a> = (&'a str, Option<(&'a str, &'a str, &'a str)>, &'a [&'a str], &'a str, Level, &'a str);
        let cases: [Case; 6] = [
            ("queued", Some(("logs/jobs.tsv", "fixture-story-gate\tgate", "fixture-story-other\tgate")), &[], "jobs", Level::Wait, "fixture-story-gate"),
            ("failed", Some(("logs/jobs.tsv", "\t0\t540\t", "\t1\t540\t")), &[], "jobs", Level::Red, "fixture-story-plants ended rc=1"),
            ("stale", None, &["src/a.rs"], "jobs", Level::Red, "src/a.rs"),
            ("undiagnosed gate", Some(("logs/fixture-story-gate.log", "affected: ok", "affected: stopped")), &[], "jobs", Level::Red, "no `affected: ok` verdict"),
            ("plants outside the tool", Some(("logs/fixture-story-plants.log", "plants: copy", "plants: copied")), &[], "jobs", Level::Red, "did not run through `cargo xtask plants`"),
            ("placeholder", Some(("role/docs/differences-from-glibc.md", "COMPAT-12", &placeholder)), &[], "placeholders", Level::Red, "differences-from-glibc.md"),
        ];
        for (what, edit, newer, check, level, msg) in cases {
            let r = fixture_run_with(&fx, &|root| {
                if let Some((rel, from, to)) = edit {
                    edit_once(root, rel, from, to);
                }
            }, newer);
            let (_, _, v) = r.iter().find(|(n, _, _)| n == check).unwrap_or_else(|| panic!("{what}: no {check} verdict"));
            assert_eq!(v.level, level, "{what}: {check}: {:?}", v.lines);
            assert!(v.lines.iter().any(|l| l.contains(msg)), "{what}: {check} does not name `{msg}`: {:?}", v.lines);
            let others: Vec<&String> = r.iter().filter(|(n, _, v)| n != check && v.level >= Level::Wait).map(|(n, _, _)| n).collect();
            assert!(others.is_empty(), "{what}: only {check} changes, not {others:?}");
        }
    }

    #[test]
    fn a_gate_that_left_full_to_the_train_is_green() {
        // no spec clause: GATE-DEV-NO-FULL. A per-fix gate never runs FULL; its log carries the train's line (where
        // the FULL line was) before its verdict, and the hand-back checks take it as an ordinary gate.
        let fx = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/precheck");
        let train = "FULL: the train's (xtask/src/main.rs: xtask (its commands are part of the gate))\naffected: ok";
        // The green fixture's own `jobs` verdict (notes for another host and a prose-only drift) is the yardstick: the
        // train's line must change nothing in it.
        let jobs = |r: Vec<(String, _, Verdict)>| r.into_iter().find(|(n, _, _)| n == "jobs").expect("a jobs verdict").2;
        let plain = jobs(fixture_run_with(&fx, &|_| {}, &[]));
        let v = jobs(fixture_run_with(&fx, &|root| edit_once(root, "logs/fixture-story-gate.log", "affected: ok", train), &[]));
        assert!(plain.level < Level::Wait, "the fixture is green: {:?}", plain.lines);
        assert_eq!((v.level, &v.lines), (plain.level, &plain.lines));
    }

    #[test]
    fn a_sync_rewriting_only_role_local_files_leaves_no_stale_files() {
        // no spec clause: XTASK-ROLE-SKIP-ISSUED. A later sync rewrites every role-local file of
        // tools/role-local-files (`.issued` among them) and nothing else: the job still tested this head's content.
        let tmp = std::env::temp_dir().join(format!("xtask-precheck-role-local-{}", std::process::id()));
        let none = BTreeSet::new();
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(tmp.join("src")).unwrap();
        fs::write(tmp.join("src/a.rs"), "x").unwrap();
        let names: Vec<&str> = role_local_names().collect();
        assert!(names.contains(&".issued"), "{names:?}");
        for n in &names {
            fs::write(tmp.join(n), "x").unwrap();
        }
        let since = SystemTime::now() - Duration::from_secs(3600);
        set_all(&tmp, SystemTime::now() - Duration::from_secs(7200));
        for n in &names {
            fs::File::open(tmp.join(n)).unwrap().set_modified(SystemTime::now()).unwrap();
        }
        assert_eq!(stale_files(&tmp, since, None, &none), Vec::<String>::new(), "only role-local files are newer");
        fs::File::open(tmp.join("src/a.rs")).unwrap().set_modified(SystemTime::now()).unwrap();
        assert_eq!(stale_files(&tmp, since, None, &none), ["src/a.rs"], "a newer source file still counts");
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn stale_files_sees_code_and_removed_entries_not_prose() {
        // no spec clause: the role-side form of dispatcher.tested_diff
        let tmp = std::env::temp_dir().join(format!("xtask-precheck-stale-{}", std::process::id()));
        let none = BTreeSet::new();
        let _ = fs::remove_dir_all(&tmp);
        for d in ["src/sub", "handoff", "target/debug", "conformance/build"] {
            fs::create_dir_all(tmp.join(d)).unwrap();
        }
        for f in ["src/a.rs", "src/sub/b.rs", "handoff/x.md", "target/debug/y", "README.md", "conformance/build/p", ".gitignore"] {
            fs::write(tmp.join(f), "x").unwrap();
        }
        fs::write(tmp.join(".gitignore"), "/target\n/conformance/build\n__pycache__/\n*.o\n").unwrap();
        let old = SystemTime::now() - Duration::from_secs(7200);
        let since = SystemTime::now() - Duration::from_secs(3600);
        set_all(&tmp, old);
        let newer = |p: &str| fs::File::open(tmp.join(p)).unwrap().set_modified(SystemTime::now()).unwrap();
        for p in ["handoff/x.md", "README.md", "target/debug/y", "conformance/build/p", "handoff"] {
            newer(p);
        }
        assert!(stale_files(&tmp, since, None, &none).is_empty(), "{:?}", stale_files(&tmp, since, None, &none));
        newer("src/sub");
        assert_eq!(
            stale_files(&tmp, since, None, &none),
            ["src/sub/"],
            "without the merge base's source: a newer code directory"
        );
        newer("src/a.rs");
        assert_eq!(stale_files(&tmp, since, None, &none), ["src/a.rs", "src/sub/"]);
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn stale_files_tells_a_removed_file_from_a_build_output() {
        // no spec clause: HANDBACK-INLOOP-CHECKS-2. After a gate, a handoff-only sync removed the ignored
        // `conformance/build` and precheck's own fuzz check wrote the nested-ignored `fuzz/target`: both directories
        // are newer, nothing tested changed. A file the merge base has and the role lost is a change.
        let tmp = std::env::temp_dir().join(format!("xtask-precheck-stale-base-{}", std::process::id()));
        let none = BTreeSet::new();
        let _ = fs::remove_dir_all(&tmp);
        let (r, b) = (tmp.join("r"), tmp.join("b"));
        for d in ["r/src/sub", "r/conformance", "r/fuzz/target/debug", "b/src/sub", "b/conformance", "b/fuzz"] {
            fs::create_dir_all(tmp.join(d)).unwrap();
        }
        for f in ["src/sub/b.rs", "conformance/run.sh", "fuzz/Cargo.toml"] {
            fs::write(r.join(f), "x").unwrap();
            fs::write(b.join(f), "x").unwrap();
        }
        fs::write(r.join("fuzz/target/debug/x"), "x").unwrap();
        fs::write(b.join("src/sub/c.rs"), "x").unwrap();
        fs::write(b.join("conformance/README.md"), "x").unwrap();
        for t in [&r, &b] {
            fs::write(t.join(".gitignore"), "/target\n/conformance/build\n").unwrap();
            fs::write(t.join("fuzz/.gitignore"), "target/\n").unwrap();
        }
        let since = SystemTime::now() - Duration::from_secs(3600);
        set_all(&tmp, SystemTime::now() - Duration::from_secs(7200));
        let newer = |p: &str| fs::File::open(r.join(p)).unwrap().set_modified(SystemTime::now()).unwrap();
        for p in ["conformance", "fuzz", "fuzz/target", "fuzz/target/debug", "fuzz/target/debug/x"] {
            newer(p);
        }
        let left = stale_files(&r, since, Some(&b), &none);
        assert!(left.is_empty(), "build outputs only: {left:?}");
        let strict = ["conformance/", "fuzz/"];
        assert_eq!(stale_files(&r, since, None, &none), strict, "strict without the base; fuzz/target ignored by fuzz/.gitignore");
        assert_eq!(stale_files(&r, since, Some(&tmp.join("absent")), &none), strict, "a base not primed is no base");
        newer("src/sub");
        assert_eq!(stale_files(&r, since, Some(&b), &none), ["src/sub/c.rs (removed)"]);
        let _ = fs::remove_dir_all(&tmp);
    }

    /// A role and merge base for the removed-at-job-start tests (#11893): the merge base's `tools/` holds a script,
    /// two files and two two-file directories; the branch removed `aliases-order-known.tsv`, all of `old/` and half of
    /// `half/` before the job, and the job's tested record says so in its `deleted=` line (tab-separated, as the sync
    /// writes it). After the job a sync deleted the job's ignored `tools/__pycache__`, so `tools/` is newer. Returns
    /// (scratch, role, base, job start, the record's job-start set).
    fn removed_case(tag: &str) -> (PathBuf, PathBuf, PathBuf, SystemTime, BTreeSet<String>) {
        let tmp = std::env::temp_dir().join(format!("xtask-precheck-removed-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let (r, b) = (tmp.join("r"), tmp.join("b"));
        for d in ["r/tools/half", "b/tools/old", "b/tools/half"] {
            fs::create_dir_all(tmp.join(d)).unwrap();
        }
        let old = ["tools/aliases-order-known.tsv", "tools/old/a.tsv", "tools/old/b.tsv", "tools/half/a.tsv"];
        for f in ["tools/run.py", "tools/keep.py", "tools/half/b.tsv"].iter().chain(&old) {
            fs::write(b.join(f), "x").unwrap();
        }
        for f in ["tools/run.py", "tools/keep.py", "tools/half/b.tsv"] {
            fs::write(r.join(f), "x").unwrap();
        }
        for t in [&r, &b] {
            fs::write(t.join(".gitignore"), "/target\n__pycache__/\n").unwrap();
        }
        let rec = tmp.join("tested");
        let tree = "content_tree=4d3dbe4334a6f7991ef7fcd6a4db2658b554309c";
        fs::write(&rec, format!("{tree}\ndeleted={}\n", old.join("\t"))).unwrap();
        let gone = deleted_at_start(&read_kv(&rec));
        let since = SystemTime::now() - Duration::from_secs(3600);
        set_all(&tmp, SystemTime::now() - Duration::from_secs(7200));
        fs::File::open(r.join("tools")).unwrap().set_modified(SystemTime::now()).unwrap();
        (tmp, r, b, since, gone)
    }

    #[test]
    fn a_file_removed_before_the_job_is_not_stale_in_a_directory_a_sync_touched() {
        // no spec clause: PRECHECK-REMOVED-AT-JOB-START (#11893). The branch removed a tracked file and a whole
        // directory before the job; a later sync's removal of an ignored build output made their directory newer.
        // The tested record names them as absent at the job's start, so nothing the job tested has changed.
        let (tmp, r, b, since, gone) = removed_case("before");
        assert_eq!(gone.len(), 4, "the record's tab-separated deleted= line: {gone:?}");
        let left = stale_files(&r, since, Some(&b), &gone);
        assert!(left.is_empty(), "removed before the job: {left:?}");
        let none = BTreeSet::new();
        assert_eq!(
            stale_files(&r, since, Some(&b), &none),
            ["tools/aliases-order-known.tsv (removed)", "tools/old (removed)"],
            "a record without deleted= keeps the strict rule"
        );
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn a_file_removed_after_the_job_started_is_stale() {
        // no spec clause: PRECHECK-REMOVED-AT-JOB-START. A tracked file and a directory that were in the tested content
        // (the record does not name them, or names only part of the directory) and that a sync removed since are
        // changes the job did not test.
        let (tmp, r, b, since, gone) = removed_case("after");
        fs::remove_file(r.join("tools/keep.py")).unwrap();
        fs::remove_dir_all(r.join("tools/half")).unwrap();
        assert_eq!(stale_files(&r, since, Some(&b), &gone), ["tools/half (removed)", "tools/keep.py (removed)"]);
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn role_changes_count_lines_the_base_lacks() {
        // no spec clause: CI's placeholders read added lines only
        let tmp = std::env::temp_dir().join(format!("xtask-precheck-changes-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(tmp.join("r/docs")).unwrap();
        fs::create_dir_all(tmp.join("b/docs")).unwrap();
        fs::write(tmp.join("b/docs/x.md"), "old line\n").unwrap();
        fs::write(tmp.join("r/docs/x.md"), "old line\nnew line\n").unwrap();
        let c = Changes::from_role(&tmp.join("r"), "docs/x.md\n", Some(&tmp.join("b")));
        assert_eq!(c.added["docs/x.md"], ["new line"]);
        let c = Changes::from_role(&tmp.join("r"), "docs/x.md\n", None);
        assert_eq!(c.added["docs/x.md"].len(), 2, "no base source: every line counts");
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn comment_lint_verdict_is_red_on_violating_added_comment() {
        // no spec clause: precheck wires comment-lint as a base-relative ratchet.
        assert!(parse_args(&["--only".into(), "comment-lint".into()]).is_ok());
        let (tmp, base, _, _) = head_repo("comment-lint");
        let opts = Opts { base: base.clone(), ..Default::default() };
        fs::write(tmp.join("src/a.rs"), "// Returns nothing.\nfn a() {}\n").unwrap();
        let ok = comment_lint_verdict(&tmp, &opts);
        assert_eq!(ok.level, Level::Ok, "{:?}", ok.lines);
        fs::write(tmp.join("src/a.rs"), "// Added on 2026-11-04.\nfn a() {}\n").unwrap();
        let red = comment_lint_verdict(&tmp, &opts);
        assert_eq!(red.level, Level::Red, "{:?}", red.lines);
        assert!(red.lines.iter().any(|l| l.contains("src/a.rs:1: date:")), "{:?}", red.lines);
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn comment_lint_verdict_skips_with_note_in_role_without_base_src() {
        // no spec clause: a synced role without a primed merge-base source returns Note, never Red on legacy lines.
        let tmp = std::env::temp_dir().join(format!("xtask-precheck-comment-role-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let (role, base) = (tmp.join("role"), tmp.join("base"));
        fs::create_dir_all(role.join("src")).unwrap();
        fs::create_dir_all(base.join("src")).unwrap();
        fs::write(base.join("src/a.rs"), "// OLD-STORY-1\nfn a() {}\n").unwrap();
        fs::write(role.join("src/a.rs"), "// OLD-STORY-1\n// Clean.\nfn a() {}\n").unwrap();
        fs::write(role.join(".changed"), "src/a.rs\n").unwrap();
        let no_base = Opts { base_src: Some(tmp.join("absent")), ..Default::default() };
        let v = comment_lint_verdict(&role, &no_base);
        assert_eq!(v.level, Level::Note, "missing base_src must skip with Note: {:?}", v.lines);
        let with_base = Opts { base_src: Some(base), ..Default::default() };
        let ok = comment_lint_verdict(&role, &with_base);
        assert_eq!(ok.level, Level::Ok, "clean added line against base_src: {:?}", ok.lines);
        fs::write(role.join("src/a.rs"), "// OLD-STORY-1\n// Added 2026-11-04.\nfn a() {}\n").unwrap();
        let red = comment_lint_verdict(&role, &with_base);
        assert_eq!(red.level, Level::Red, "violating added line against base_src: {:?}", red.lines);
        assert!(red.lines.iter().any(|l| l.contains("src/a.rs:2: date:")), "{:?}", red.lines);
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_steps_and_precheck_share_the_cheap_list() {
        // no spec clause: every cheap step has a runner and a fix
        for s in CHEAP_STEPS {
            assert!(!fix(s).is_empty(), "{s}");
        }
        let static_names: BTreeSet<&str> = crate::static_list().iter().map(|(n, _)| *n).collect();
        for (s, c) in STATIC_SAME_AS_CHEAP {
            assert!(static_names.contains(s) && CHEAP_STEPS.contains(c), "{s} / {c}");
        }
    }
}
