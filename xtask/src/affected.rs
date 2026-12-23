//! `cargo xtask affected (--list | --run) [--base <ref>] [--files <path>...] [--only <names>]`: list (`--list`) or run
//! (`--run`) only the tests a change can affect. One of `--list` or `--run` is required; without either, the command
//! prints [`USAGE`] and exits 2 so a gate invocation missing `--run` cannot silently exit 0 without running tests.
//!
//! Compiling the workspace is cheap; running the full test suite and conformance programs is expensive. This command
//! maps changed files to affected tests CONSERVATIVELY: when unsure, it selects more. A missed affected test is a bug;
//! an extra test is only cost. The full two-machine gate (`cargo xtask test`) still runs once at merge.
//!
//! Changed files come from `git status --porcelain` (including untracked files) plus
//! `git diff --name-only $(git merge-base HEAD <base>)` (default `origin/main`, else `main`; `AFFECTED_BASE` overrides
//! the default for a branch stacked on an unmerged parent). In trees without git history (VM role trees synced by
//! `sync_tree.sh`), the list comes from `.changed`. `--files` replaces the git query with an explicit list.
//!
//! `--run --repeat N` runs a flake check: run 1 executes the full `--run`; runs 2..N rerun only the selected tests
//! against the products built in run 1 (skipping prechecks, stubs, policy checks, clippy, and products build). Each
//! run's verdict is printed with its index, followed by `repeat: P of N runs passed`; any failure fails the command
//! and lists the failing runs. Run 1 logs to `target/affected.log`, run k to `target/affected.run<k>.log`. FULL
//! escalations are refused under `--repeat` because `cargo xtask test` rebuilds products each time; use `--only`.
//!
//! # Rules, in order of precedence
//!
//! 1. ESCALATE TO FULL (workspace clippy and `cargo xtask test`): `csys/` (except assembly sources, rule 6),
//!    `crates/abi`, package-root `build.rs`, `Cargo.toml`/`Cargo.lock` (except `fuzz/`'s separate workspace, which
//!    selects only `fuzz-check`), toolchain files, `xtask/` (except this module, rule 7 modules, and xtask test code:
//!    `xtask/tests/` or a source whose base diff stays inside its trailing `#[cfg(test)]` module, D-X.41), generated
//!    tables and their inputs (`spec/clauses.tsv`, `symbols.tsv`, `primitives.tsv`, `spec/abi`, `spec/unicode`,
//!    `*_gen.rs`, `tables.rs`, `builtin_items.rs`, `include/`; except math wiring, coefficients, fits, and tables
//!    generator, rule 8), product crates, linker/export lists under `crates/` (packaging scripts under `tools/deb`
//!    follow rule 2), non-Rust files under a crate's `src/`, and unknown paths.
//! 2. DOCS ONLY (`docs/`, `plan/`, `handoff/`, `results/`, top-level `*.md`, `spec/**/*.md`, `spec/behaviour`,
//!    `spec/schedule.tsv`, top-level `tools/`): `stubs` (which runs `trace`), policy checks, and `cargo xtask static`,
//!    with no tests. A file quoted as a path on a non-comment code line (e.g. `spec/behaviour/*.glibc.txt`,
//!    `docs/codemap/symbols.tsv`, `tools/probe/probe`) selects its readers (D-X.35); a file named only by xtask code
//!    selects only the xtask tests that read it via `file_readers`, not the whole xtask suite (D-X.219). A tool
//!    reached indirectly (invoked by another tool or found by directory listing) maps via `TOOL_REACH`.
//! 3. Conformance: `conformance/c/*.c` selects that program and tests naming it; `conformance/c/*.h` selects programs
//!    that `#include` it (all programs if none) and tests naming it; `conformance/run.sh` and `conformance/tools`
//!    select every conformance program.
//! 4. Rust source of a crate:
//!    * `core`, `boundary`, `legacy`, `math`: NARROWED via the module graph. The changed file belongs to a top-level
//!      module (a file, directory, or one file of `boundary/src/posix`). Affected modules are its reverse closure over
//!      textual references (`m::` or words in `use` statements; `mod` declarations excluded) across crates that may
//!      use it. Affected sections are those of affected `posix/sNN_*` modules plus section 0. A test target or
//!      conformance program is selected if it carries an affected section (`sNN_`, `§N`, `sN_...`, `D-N.`), references
//!      an affected module, or carries no section. Root files (`lib.rs`, `main.rs`) and `pub use` re-exports are not
//!      narrowed.
//!    * Every other crate (`kernel`, `rt`, `mem`, `ld`, `native`, ...) and root files: WIDE — every test target of
//!      every transitive dependent crate (including dev-dependencies) and every conformance program.
//!    * Dependency edges (`build_closures`, every tier): a crate's own dependencies always count; onward edges count
//!      only when that crate's test build compiles a module naming the next crate under active features
//!      (`#[cfg(feature)]`/`any(feature)`). For example, `niji-math` depends on `niji-boundary` with `selftest` only,
//!      and `niji-boundary` uses `niji-ld` only in product-only `bootstrap`/`ld`/`arch`, so loader changes skip
//!      `niji-math`.
//! 5. Test files: that target plus same-crate targets naming it (`#[path]`, `include!`); files in a `tests/` support
//!    directory select targets naming or compiling them. Examples, benches, and other crate files run clippy only
//!    (unless an example is run by a gate step).
//! 6. Assembly sources under `csys/src/**/*.S`: `.globl`/`.weak` and `niji_` symbols are followed to non-declaration
//!    Rust and conformance users (selected via rules 3–5), plus tests naming the file and clippy on the crate building
//!    csys; computed live from the tree. Escalates to FULL when unsure (new/deleted/generated/C files, symbol-defining
//!    macros, `#include`/`.set`, non-`niji_` exports, cross-csys/link-list/script/xtask refs, or no users).
//!    In `direct` tier only: exported symbols unlisted in `MACHINE_EXPORTS` map via `abi_reach` (naming targets,
//!    calling programs, and `spec/symbols.tsv` section; FULL if none); trait-method users select their module; symbols
//!    named by `XTASK_ASM_STEPS` select that command; `so.rs` ld.so-only files add `LOADER_TARGETS`; unreadable files
//!    stay FULL while adding `csys_labels` namers; `csys/start/*.S` selects naming targets (FULL if none);
//!    `csys/owner/owner.S` selects naming targets and every conformance program (`crt_map`).
//! 7. Xtask modules: `XTASK_AUDITS` (policy, symgap, status, schedule, plants) selects xtask unit tests, clippy,
//!    policy checks, and its own commands; `XTASK_TOOLS` (off-product tools: records, views, static checks, bench,
//!    reports) selects xtask unit tests, clippy, and `cargo xtask static`; leaf rows of `XTASK_TRAIN` (D-X.262) select
//!    their prechecks/commands, xtask unit tests, clippy, and `cargo xtask static`. Product builds, shared generators,
//!    test runners, and `main.rs` escalate (`hottext.rs` also selects start-up layout tests).
//! 8. Math wiring and tables (all tiers except `full`): `crates/boundary/src/posix/s10_math.tsv`, `s10_math_gen.rs`,
//!    and `csys/src/adapter/math_*.c` select `Selection::math_exports` plus `cargo xtask math-gen --check`;
//!    `crates/math/src/coeffs/<family>.rs` selects `coeffs`, `math_exports`, and `cargo xtask tables --check`;
//!    `crates/math/fits/<name>.fit` adds `cargo xtask remez --check <fit>` (removed fits escalate);
//!    `crates/mathtools/src/tables.rs` selects its own crate mapping, the coeff selection, `tables --check`, and
//!    `kernel-index --check`. Other `fits/` files and generated files escalate under rule 1.
//! 9. Image-wide and start-up layout (additive, every tier): changes reaching `libc.a` (`Repo::reaches_image`: normal
//!    deps of `crates/libc-so/` outside test-only or disabled feature modules, csys sources/headers, `crates/libc-so/`,
//!    `IMAGE_TOOLS`) select [`LAYOUT_TESTS`] and [`IMAGE_WIDE_TESTS`] (D-X.240). Changes reaching only `ld.so`
//!    (`Repo::loader_only`: boundary's `ld`/`arch`, `crates/ld-so/`) select [`IMAGE_WIDE_TESTS`] and `niji-ld`
//!    products tests (`Selection::product_tests`).
//! 10. Prechecks (additive, every tier): generator inputs/outputs (`GEN_PRECHECKS`) run their checks in-process first;
//!     any FULL escalation runs all `precheck::CHEAP_STEPS` (`stubs` first) before heavier steps.
//!
//! # Tiers, scheduling, and other modes
//!
//! * `--tier direct` (default, per-fix gates): applies `Selection::narrow_direct` to every crate's non-root module —
//!   the changed module, its one-hop users, targets naming either (excluding hubs and test-support), and spec sections
//!   of those modules and of C entries whose bodies name them (no reverse closure, no section 0, no sectionless
//!   fallback). Generated entry tables (`ENTRY_TABLES`) whose base diff (`git` or `.changed.abi`) modifies only entries
//!   (`entry_change`) select by changed/enclosing entries instead of the whole module, without adding dependents' unit
//!   tests (likewise for crate `tests/` files).
//! * `--tier wide`: applies rule 4 as above. `--tier full`: runs everything (`cargo xtask test`).
//! * Train-deferred escalations (D-X.142): in `direct` and `wide`, escalations do not run FULL locally (the CI train
//!   runs FULL on the merged tree). Each escalated file selects a bounded set via `TrainClass::of` and
//!   `Selection::bounded` (`XTASK_TRAIN` per xtask module) plus `cargo xtask static` and `precheck::CHEAP_STEPS`,
//!   printing `FULL: the train's (<file>: <reason>)`. `select_opts` (`bench-rows`) and `--reverse` still treat
//!   escalations as FULL.
//! * Bounded parallel execution (D-X.176, `run_steps`): products build, xtask tests, and crate test passes run as
//!   dependency-ordered steps (crate passes in order; product-reading tests after products build; non-product xtask
//!   tests beside products when memory holds `SIDE_BY_SIDE_BYTES`) up to `step_slots` at once (bounded by `STEP_BYTES`
//!   and `STEP_CPUS`). Steps holding a nextest test group never overlap; console and log output stay in step order.
//! * `--replay <records>`: checks that recorded gate failures fall inside a tier (`replay`).
//! * `--reverse`: attributes failed tests (`--failed`, `--failed-from`) to merged branches
//!   (`--branch <name>=<file-list>`) using forward `select_tier` and `selects`. FULL-escalating branches report low
//!   confidence. Outputs JSON on stdout and a summary on stderr (see [`REVERSE_HELP`]).
//! * `--only <names>`: runs only the named targets, `conformance:<program>`, `lib:<crate>`, or `xtask`, skipping
//!   stubs, policy checks, and clippy (labelled `NOT A GATE`).
//!
//! Always: `stubs`, policy checks (`purity`, `unsafe-audit`, `csys-audit`), and clippy
//! (`--all-targets --all-features -D warnings`) on every changed crate.
//!
//! Known limit: the module graph follows names, not types. A trait method called without naming its module is not
//! seen, which is why the full gate runs once at merge.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::time::{Duration, Instant};

mod repo;
mod select;
mod classify;
mod readers;
mod reach;
mod output;
mod run;
mod reverse;
mod memory;
/// This module's checks of `cargo xtask static` (build.rs collects them; `static_list` sorts them by name).
pub(crate) const STATIC_CHECKS: &[(&str, crate::StaticCheck)] = &[
    ("machine-exports", machine_exports_check),
];

#[cfg(test)]
mod tests;

pub(crate) use self::repo::*;
pub(crate) use self::select::*;
pub(crate) use self::classify::*;
pub(crate) use self::readers::*;
pub(crate) use self::reach::*;
pub(crate) use self::output::*;
pub(crate) use self::run::*;
pub(crate) use self::reverse::*;

/// Crates whose changes are narrowed through the module graph.
const NARROW: &[&str] = &["niji", "niji-boundary", "niji-legacy", "niji-math"];
/// xtask sources that name csys symbols only to check the csys source or products, from `cargo xtask static` and
/// `cargo xtask so` (D-X.34): a reference from one of them is not a runtime user of the symbol. `so.rs` names the
/// interpreter's entry (its pre-relocation check) and the targets of its tool-name aliases (`niji_machine_strlen`),
/// which its own link checks reject when missing; `gotdata.rs` names the C and assembly objects the release library
/// may read through the GOT (D-X.244).
const STATIC_CHECKERS: &[&str] = &["xtask/src/classed.rs", "xtask/src/gotdata.rs", "xtask/src/jcc.rs", "xtask/src/so.rs"];

/// The layout contracts (D-X.48): the manifest names the csys symbols whose placement it holds, and its checker names
/// them in its unit tests. A csys symbol named here selects `cargo xtask layout-check` on fresh products, not FULL.
const LAYOUT_CONSUMERS: &[&str] = &["layout/contracts.tsv", "xtask/src/layout.rs"];
const LAYOUT_CHECK: &str = "layout-check";

/// Generated tables of entries (one `#[repr]` type per row of `spec/abi/layouts.tsv`, written by
/// `cargo xtask abi-gen`). In the direct tier, a change that only adds, removes, or changes entries
/// ([`entry_change`]) selects by the changed entries (`Selection::narrow_direct` with those entries), not by module.
const ENTRY_TABLES: &[&str] = &["crates/abi/src/layout.rs", "crates/abi/src/layout_aarch64.rs"];
/// The directory whose base diff (`git diff -U0`, or the sync's `.changed.abi` in a tree without history) holds
/// [`ENTRY_TABLES`].
const ENTRY_DIFF_DIR: &str = "crates/abi/";

/// The libc product manifest. The programs of [`LAYOUT_TESTS`] link `-static -nostdlib` against `niji-crt1.o` and
/// `libc.a` only (never `ld.so` or `libm.a`), so what this manifest links is what they measure.
const IMAGE_MANIFEST: &str = "crates/libc-so/Cargo.toml";

/// Test targets that measure the linked image of a static program rather than one function: start-up and
/// short-program page-fault bounds, hot-text range and start-up `.rodata1` / `.data1` sections
/// (`hot_text_products`), first allocation text and metadata pages (`heap_meta_products`), and `.lbss` placement of
/// `libc.a`'s large tables (`cold_bss_products`). Code or data growth anywhere in `libc.a` can shift start-up pages,
/// so every change reaching the image selects them. Because they need built products, `cargo xtask so` runs first and
/// checks every layout contract (`layout::check_products`, D-X.48/D-X.49) at its end. `cargo xtask plants` builds any
/// plant whose command names one of these targets with tracing enabled.
pub(crate) const LAYOUT_TESTS: &[(&str, &str)] = &[(crate::products_area::PACKAGE, "hot_text_products"), (crate::products_area::PACKAGE, "heap_meta_products"), (crate::products_area::PACKAGE, "cold_bss_products")];

/// Selected by rule 9 with [`LAYOUT_TESTS`], and without them for a change only `ld.so` links: the test targets that
/// hold the whole built library to a bound on what it does rather than test one interface. `sandbox_products` runs
/// start-up and the common paths under a server's seccomp profile, where one new system call from anywhere in
/// `libc.a` or `ld.so` kills the program (D-X.240). They carry no section, and the direct tier selects nothing by
/// that, so the image rule names them. They measure no layout: plants and `run_selects_layout` keep naming only
/// [`LAYOUT_TESTS`].
pub(crate) const IMAGE_WIDE_TESTS: &[(&str, &str)] = &[(crate::products_area::PACKAGE, "sandbox_products")];

/// xtask sources that shape the linked image itself (hot-text grouping, start-up state placement, archive build). They
/// escalate to FULL anyway; named here so the image rule explicitly records what it covers.
const IMAGE_TOOLS: &[&str] = &["xtask/src/hottext.rs", "xtask/src/coldbss.rs", "xtask/src/so.rs"];

/// The base ref when `--base` is absent: `AFFECTED_BASE` if set and non-empty, else `origin/main`.
fn default_base(env: Option<String>) -> String {
    env.map(|b| b.trim().to_string()).filter(|b| !b.is_empty()).unwrap_or_else(|| "origin/main".to_string())
}

/// One-line usage printed (exit 2) when `affected` is given neither `--list` nor `--run`. There is no default mode,
/// preventing a gate invocation missing `--run` from silently listing and exiting 0 without running tests.
pub const USAGE: &str = "usage: cargo xtask affected (--list | --run) [--base <ref>] [--files <path>...] [--only <names>] [--tier direct|wide|full] [--with-exports] [--repeat <n>]  or  affected --replay <records> [--tier direct|wide|full]  or  affected --reverse (--failed <test-id>... | --failed-from <log>) --branch <name>=<file-list>... [--tier direct|wide|full]; --list prints the selection, --run runs it, one of them is required (but with --replay or --reverse); --repeat <n> with --run builds once and runs the tests n times; --help explains --reverse";

/// `affected --help`: the `--reverse` interface, printed after [`USAGE`].
pub const REVERSE_HELP: &str = "\
--reverse: which merged branches' changes select each failed test (attribution for a train gate).
  --failed <test-id>...    failed tests as the gate's summary names them, one argument each (quote them):
                           the text after `FAILED: ` (`crate::target name`, `crate name` for unit tests,
                           `xtask::bin/xtask name`), or `conformance:<program>`; may repeat
  --failed-from <log>      read the ids from a gate log or summary: every `FAILED: <id>` line and every
                           `conformance FAILED: <program>: ...` line (others, e.g. `STEP FAILED:`, are skipped)
  --branch <name>=<path>   a branch and the file listing its changed paths (one per line, `#` and blank lines
                           skipped); may repeat; names must be unique
  --tier direct|wide|full  the tier the gate ran (default direct, as forward mode)
The selection rules are forward mode's own (`select_tier`, then the membership rule `selects`). The changed files
come only from the lists: no header or xtask diff is read, so a changed `csys/include` header or xtask source
escalates to FULL, as forward `--files` does.
stdout: one JSON object, stable shape (version 1):
  {\"version\":1,\"tier\":\"direct\",
   \"branches\":[{\"name\":\"b\",\"files\":3,\"full\":false}],
   \"failed\":[{\"test\":\"niji::x y\",\"kind\":\"target|lib|xtask|conformance\",
               \"branches\":[{\"branch\":\"b\",\"confidence\":\"high|low\",\"full\":false,
                             \"reasons\":[{\"file\":\"crates/core/src/x.rs\",\"rule\":\"<why>\",\"full\":false}]}]}],
   \"unattributed\":[\"<test ids no branch selects>\"]}
  A branch whose change escalates to FULL selects every test: its reasons have \"full\":true and a rule
  \"FULL: <why>\"; when every reason of a claim is FULL the claim has \"confidence\":\"low\" (else \"high\", and
  the summary names the specific files). branches[].full: the branch's whole selection is FULL.
stderr: a short human summary (one line per failed test). Exit 0 when the attribution ran (also with
unattributed tests), 1 on an error (unreadable list, malformed --branch, duplicate name).";

/// `--list` prints the selection; `--run` runs it. Exactly one is required (except with `--replay`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    List,
    Run,
}

/// The parsed arguments of `cargo xtask affected`.
#[derive(Debug)]
struct Opts {
    base: String,
    mode: Option<Mode>,
    with_exports: bool,
    files: Option<Vec<String>>,
    only: Option<String>,
    tier: Tier,
    replay_file: Option<String>,
    /// `--reverse` mode and its inputs: failed test ids, a log to read more from, and `(branch, list path)` pairs.
    reverse: bool,
    failed: Vec<String>,
    failed_from: Option<String>,
    branches: Vec<(String, String)>,
    /// `--repeat N`: run the selection N times, building once.
    repeat: Option<usize>,
    help: bool,
}

impl Opts {
    /// The mode to act in, or `None` when the command must be refused with [`USAGE`] (exit 2). `--replay` and
    /// `--reverse` are modes of their own (they read records or lists, run nothing) and need neither flag.
    fn mode(&self) -> Option<Mode> {
        if self.replay_file.is_some() || self.reverse { Some(self.mode.unwrap_or(Mode::List)) } else { self.mode }
    }
}

/// The values after a list flag (`--files`, `--failed`): every following argument up to the next `--` flag.
fn list_values<'a>(it: &mut std::slice::Iter<'a, String>) -> Vec<String> {
    let mut v = Vec::new();
    while let Some(f) = it.clone().next().filter(|f| !f.starts_with("--")) {
        v.push(f.clone());
        it.next();
    }
    v
}

fn parse_args(args: &[String], default_base: String) -> Result<Opts, String> {
    let mut o = Opts { base: default_base, mode: None, with_exports: false, files: None, only: None, tier: Tier::Direct, replay_file: None, reverse: false, failed: Vec::new(), failed_from: None, branches: Vec::new(), repeat: None, help: false };
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--help" | "-h" => o.help = true,
            "--reverse" => o.reverse = true,
            "--failed" => o.failed.extend(list_values(&mut it)),
            "--failed-from" => o.failed_from = Some(it.next().ok_or("--failed-from needs a log file")?.clone()),
            "--branch" => {
                let b = it.next().ok_or("--branch needs <name>=<file-list>")?;
                let (n, p) = b.split_once('=').filter(|(n, p)| !n.is_empty() && !p.is_empty()).ok_or(format!("--branch `{b}`: want <name>=<file-list>"))?;
                if o.branches.iter().any(|(m, _)| m == n) {
                    return Err(format!("--branch: `{n}` given twice"));
                }
                o.branches.push((n.to_string(), p.to_string()));
            }
            "--base" => o.base = it.next().ok_or("--base needs a ref")?.clone(),
            "--tier" => o.tier = Tier::parse(it.next().ok_or("--tier needs direct, wide or full")?)?,
            "--replay" => o.replay_file = Some(it.next().ok_or("--replay needs a records file")?.clone()),
            "--run" | "--list" => {
                let m = if a == "--run" { Mode::Run } else { Mode::List };
                if o.mode.is_some_and(|prev| prev != m) {
                    return Err(format!("--list and --run together: give one ({USAGE})"));
                }
                o.mode = Some(m);
            }
            "--with-exports" => o.with_exports = true,
            "--repeat" => {
                let n = it.next().ok_or("--repeat needs a count")?;
                o.repeat = Some(n.parse::<usize>().ok().filter(|n| (1..=MAX_REPEAT).contains(n)).ok_or(format!("--repeat `{n}`: want a count from 1 to {MAX_REPEAT}"))?);
            }
            "--only" => o.only = Some(it.next().ok_or("--only needs a list: <target>[,crate::target][,conformance:<program>][,lib:<crate>][,xtask]")?.clone()),
            "--files" => o.files = Some(list_values(&mut it)),
            other => return Err(format!("unknown argument `{other}` ({USAGE})")),
        }
    }
    if o.reverse {
        if o.mode == Some(Mode::Run) {
            return Err("--reverse runs nothing: drop --run".into());
        }
        if o.files.is_some() || o.only.is_some() || o.replay_file.is_some() {
            return Err("--reverse takes its files from --branch lists, not --files, --only or --replay".into());
        }
    } else if !o.failed.is_empty() || o.failed_from.is_some() || !o.branches.is_empty() {
        return Err("--failed, --failed-from and --branch need --reverse".into());
    }
    if o.repeat.is_some() && (o.mode != Some(Mode::Run) || o.reverse || o.replay_file.is_some()) {
        return Err("--repeat reruns a --run: give --run (not --list, --replay or --reverse)".into());
    }
    Ok(o)
}

/// `cargo xtask affected`: exit 2 with [`USAGE`] when neither `--list` nor `--run` is given, 1 on any other error.
pub fn main(root: &Path, args: &[String]) -> ExitCode {
    // AFFECTED_BASE: the ref a stacked branch (one cut from an unmerged parent) selects against; `--base` wins.
    let result = parse_args(args, default_base(std::env::var("AFFECTED_BASE").ok())).and_then(|o| match o.mode() {
        _ if o.help => {
            println!("{USAGE}\n{REVERSE_HELP}");
            Ok(Some(()))
        }
        None => Ok(None),
        Some(mode) => execute(root, &o, mode, &mut run_selection).map(Some),
    });
    match result {
        Ok(Some(())) => ExitCode::SUCCESS,
        Ok(None) => {
            eprintln!("{USAGE}");
            ExitCode::from(2)
        }
        Err(e) => {
            eprintln!("xtask affected: {e}");
            ExitCode::FAILURE
        }
    }
}

/// The selection of a forward `affected` command without `--only`, in `o.tier`: its files (`--files`, else the tree's
/// changes against the base, with `extra` added when given) and the repository with the base diffs that refine them.
fn base_selection(root: &Path, o: &Opts, extra: Option<&str>) -> Result<(Repo, Vec<String>, Selection), String> {
    let files = match &o.files {
        Some(f) => f.clone(),
        None => {
            let mut f = changed_files(root, &o.base)?;
            if let Some(x) = extra.filter(|x| !f.iter().any(|c| c == x)) {
                f.push(x.to_string());
            }
            f
        }
    };
    let mut repo = Repo::load(root);
    // D-X.41: the xtask diff describes the base comparison only; `--files` has no diff and escalates to FULL.
    repo.xtask_diff = if o.files.is_some() { None } else { git_xtask_diff(root, &o.base).or(repo.xtask_diff) };
    // Entry tables follow the same rule: without a diff they select by their module.
    repo.entry_diff = if o.files.is_some() { None } else { git_base_diff(root, &o.base, ENTRY_DIFF_DIR).or(repo.entry_diff) };
    let sel = select_tier(&repo, &files, o.tier);
    Ok((repo, files, sel))
}

/// Whether the forward command `cargo xtask affected <args>` (`args`: words after `affected`), run in `root`, selects
/// a start-up layout measurement ([`LAYOUT_TESTS`] or `layout-check`). `extra` (a plant's file, which the command sees
/// changed) joins the changed files when they come from the tree. Returns `None` when unsure: invalid arguments, a
/// mode other than `--run`, `--only`/`--replay`/`--reverse`, or no base to compare against.
pub(crate) fn run_selects_layout(root: &Path, args: &[String], extra: &str) -> Option<bool> {
    let o = parse_args(args, default_base(std::env::var("AFFECTED_BASE").ok())).ok()?;
    if o.only.is_some() || o.reverse || o.replay_file.is_some() || o.help || o.mode() != Some(Mode::Run) {
        return None;
    }
    let (_, _, sel) = base_selection(root, &o, Some(extra)).ok()?;
    Some(sel.xtask_cmds.contains(LAYOUT_CHECK) || LAYOUT_TESTS.iter().any(|(k, t)| sel.tests.contains_key(&(k.to_string(), t.to_string()))))
}

/// Why a change to `path` reaches no product of `cargo xtask so` (`libc.a`, `libc.so.6`, `ld.so`, crt objects,
/// utilities) by [`classify`]: a record or view input (read by `cargo xtask static` only), an xtask tool module
/// ([`XTASK_TOOLS`]), audit module ([`XTASK_AUDITS`]), leaf step module ([`XTASK_TRAIN`]), or xtask's integration
/// tests. A plant on a leaf step module whose command reads products uses the existing build. Returns `None` if it may
/// reach a product (including `affected.rs`, called by the product build's layout step).
pub(crate) fn reaches_no_product(path: &str) -> Option<&'static str> {
    match classify(path)? {
        Class::Records => Some("a record or view input under records/, read by `cargo xtask static` only"),
        Class::XtaskTool => Some("an xtask tool module off the product path (XTASK_TOOLS)"),
        Class::XtaskAudit(_) => Some("an xtask audit module, a leaf no product step calls (XTASK_AUDITS)"),
        Class::XtaskStep => Some("an xtask step module, a leaf only its own steps run (XTASK_TRAIN)"),
        Class::XtaskTestCode => Some("xtask's integration tests (xtask/tests/)"),
        _ => None,
    }
}

/// The tests `cargo xtask mutants` runs on the mutants of one crate: what the direct tier selects for the crate's
/// changed files, without what reads the products (cargo-mutants rebuilds only the crate's tests, so a products test
/// would see the unmutated products).
#[derive(Debug, Default, PartialEq)]
pub(crate) struct MutantTests {
    pub(crate) krate: String,
    pub(crate) files: Vec<String>,
    /// The packages whose tests run (`--test-package`), the mutated crate first; empty when none of its selection runs.
    pub(crate) packages: Vec<String>,
    /// `cargo test` arguments after the packages: target flags, then `--` and libtest arguments when there are any.
    pub(crate) args: Vec<String>,
    /// What the direct tier selects or decides that does not run here, each with why.
    pub(crate) left_out: Vec<String>,
}

/// [`MutantTests`] for each crate that holds some of `files` (paths under a crate's directory), in crate order, and
/// the files of no crate.
pub(crate) fn mutant_tests(root: &Path, files: &[String]) -> (Vec<MutantTests>, Vec<String>) {
    let repo = Repo::load(root);
    let mut by: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut stray = Vec::new();
    for f in files {
        match repo.crates.iter().filter(|c| f.starts_with(&format!("{}/", c.dir))).max_by_key(|c| c.dir.len()) {
            Some(c) => by.entry(c.name.clone()).or_default().push(f.clone()),
            None => stray.push(f.clone()),
        }
    }
    let plans = by.into_iter().map(|(krate, files)| crate_mutant_tests(root, &repo, krate, files)).collect();
    (plans, stray)
}

fn crate_mutant_tests(root: &Path, repo: &Repo, krate: String, files: Vec<String>) -> MutantTests {
    let sel = select_tier(repo, &files, Tier::Direct);
    let mut t = MutantTests { krate, files, ..MutantTests::default() };
    for why in sel.full.iter().chain(&sel.train) {
        t.left_out.push(format!("the FULL gate's part ({why}): only the direct tier's tests run here"));
    }
    if t.krate == "xtask" {
        // xtask's tests are its own suite, split by what reads the products as the direct tier runs them.
        let (beside, after, units) = xtask_test_split(root);
        t.packages.push(t.krate.clone());
        t.args = beside.get(3..).unwrap_or_default().to_vec();
        if let Some(a) = after.get(3..).filter(|a| !a.is_empty()) {
            t.left_out.push(format!("xtask {} (run the products)", a.join(" ")));
        }
        if let Some(u) = units.get(5..).filter(|u| !u.is_empty()) {
            t.left_out.push(format!("xtask unit tests {} (read the products)", u.join(" ")));
        }
        return t;
    }
    let mut per: BTreeMap<&str, (Vec<&str>, bool)> = BTreeMap::new();
    for (c, target) in sel.tests.keys() {
        per.entry(c).or_default().0.push(target);
    }
    for c in sel.libs.keys() {
        per.entry(c).or_default().1 = true;
    }
    // A FULL escalation selects no crate test of the direct tier's own: the crate's own suite stands in.
    if !per.contains_key(t.krate.as_str()) && !sel.full.is_empty() {
        let own: Vec<&str> = repo.targets.iter().filter(|x| x.krate == t.krate).map(|x| x.name.as_str()).collect();
        let lib = repo.crates.iter().any(|c| c.name == t.krate);
        per.insert(t.krate.as_str(), (own, lib));
    }
    let mut lib_flag = None;
    let mut bins = Vec::new();
    // The mutated crate first, then the others in name order.
    let order: Vec<&str> = per.keys().copied().filter(|c| *c == t.krate).chain(per.keys().copied().filter(|c| *c != t.krate)).collect();
    for c in order {
        let (ts, lib) = &per[c];
        if c == "xtask" {
            t.left_out.push("xtask's tests (another suite; a crate change reaches them through the FULL gate)".into());
            continue;
        }
        let (early, early_lib, late, late_lib) = first_pass_split(repo, root, c, ts, *lib);
        for x in &late {
            t.left_out.push(format!("{c}::{x} (runs the products)"));
        }
        if late_lib {
            t.left_out.push(format!("{c} unit tests (its sources name the products)"));
        }
        if early.is_empty() && !early_lib {
            continue;
        }
        t.packages.push(c.to_string());
        if early_lib {
            lib_flag.get_or_insert(unit_tests_flag(repo, c));
        }
        // An area binary runs whole: its module filter would also filter the other packages' tests.
        bins.extend(crate::products_area::cargo_selection(c, &early).0);
    }
    if !t.packages.first().is_some_and(|p| *p == t.krate) {
        t.packages.clear();
        return t;
    }
    t.args.extend(lib_flag.map(str::to_string));
    t.args.extend(bins);
    t
}

/// Runs a selection: `run_selection`, or a recorder in the unit tests. The last argument is the run's number (1-based;
/// above 1 only under `--repeat`, where a later run builds nothing).
type Runner<'a> = dyn FnMut(&Path, &Repo, &Selection, bool, usize) -> Result<(), String> + 'a;

/// The work of one `affected` command; `runner` runs a selection when the mode is `--run`.
fn execute(root: &Path, o: &Opts, mode: Mode, runner: &mut Runner<'_>) -> Result<(), String> {
    let tier = o.tier;
    if o.reverse {
        let mut failed = o.failed.clone();
        if let Some(path) = &o.failed_from {
            let text = fs::read_to_string(path).map_err(|e| format!("--failed-from {path}: {e}"))?;
            failed.extend(failed_ids_of(&text).into_iter().filter(|id| !o.failed.contains(id)));
        }
        let mut branches = Vec::new();
        for (name, path) in &o.branches {
            let text = fs::read_to_string(path).map_err(|e| format!("--branch {name}={path}: {e}"))?;
            branches.push((name.clone(), branch_files(&text)));
        }
        // The lists are the branches' changes, not this tree's: no header or xtask diff of the local tree applies.
        let repo = Repo { hdr_diff: None, xtask_diff: None, entry_diff: None, ..Repo::load(root) };
        let (atts, full) = reverse(&repo, &failed, &branches, tier);
        print!("{}", reverse_json(tier, &branches, &full, &atts));
        eprint!("{}", reverse_summary(tier, &branches, &full, &atts));
        return Ok(());
    }
    if let Some(path) = &o.replay_file {
        let repo = Repo::load(root);
        let text = fs::read_to_string(path).map_err(|e| format!("--replay {path}: {e}"))?;
        let (report, misses) = replay(&repo, &text, tier);
        print!("{report}");
        return if misses == 0 { Ok(()) } else { Err(format!("replay: {misses} failures outside the {tier:?} tier")) };
    }
    if let Some(list) = &o.only {
        let repo = Repo::load(root);
        let sel = select_only(&repo, list)?;
        print_selection(&repo, &[], &sel);
        return if mode == Mode::Run { run_repeated(o.repeat, &sel, &mut |run| runner(root, &repo, &sel, o.with_exports, run)) } else { Ok(()) };
    }
    let (repo, files, sel) = base_selection(root, o, None)?;
    println!("tier: {tier:?} (per-fix gates: direct; the landing gate runs everything)");
    print_selection(&repo, &files, &sel);
    if mode == Mode::Run { run_repeated(o.repeat, &sel, &mut |run| runner(root, &repo, &sel, o.with_exports, run)) } else { Ok(()) }
}

/// Maximum runs accepted by `--repeat` (allows flake checks like 1000 runs while rejecting typos like 10^6).
const MAX_REPEAT: usize = 100_000;

/// Log filename for run `run` under `target/`: `affected.log` for the first (or only) run so downstream log readers
/// find it at the standard path, and `affected.run<k>.log` for subsequent `--repeat` runs.
fn run_log_name(run: usize) -> String {
    if run <= 1 { "affected.log".into() } else { format!("affected.run{run}.log") }
}

/// Whether run `run` builds products given `needed`: only run 1 builds; later `--repeat` runs reuse run 1's build.
fn builds_in_run(run: usize, needed: bool) -> bool {
    needed && run <= 1
}

/// Whether run `run` runs prechecks, stubs, policy checks, and clippy: only run 1 (later `--repeat` runs test the
/// same tree).
fn checks_in_run(run: usize) -> bool {
    run <= 1
}

/// Run a selection once (without `--repeat`) or `repeat` times. Run 1 executes the full `--run` (prechecks, checks,
/// clippy, products build, and tests); runs 2.. rerun only the selected tests on run 1's products. Prints each run's
/// result and pass count, failing if any run fails. Refuses FULL selections because `cargo xtask test` rebuilds
/// products on every run.
fn run_repeated(repeat: Option<usize>, sel: &Selection, run: &mut dyn FnMut(usize) -> Result<(), String>) -> Result<(), String> {
    let Some(n) = repeat else { return run(1) };
    if !sel.full.is_empty() {
        return Err(format!("--repeat: the selection escalated to FULL ({}); a FULL run rebuilds the products every time, so name the targets to repeat with --only", sel.full.join("; ")));
    }
    let mut failed = Vec::new();
    for i in 1..=n {
        println!("=== repeat: run {i} of {n}{}", if i == 1 { " (builds)" } else { " (reuses run 1's build)" });
        match run(i) {
            Ok(()) => println!("repeat: run {i} of {n}: ok"),
            Err(e) => {
                println!("repeat: run {i} of {n}: FAILED ({e}), log target/{}", run_log_name(i));
                failed.push(i.to_string());
            }
        }
    }
    println!("repeat: {} of {n} runs passed{}", n - failed.len(), if failed.is_empty() { String::new() } else { format!("; failed runs: {}", failed.join(", ")) });
    if failed.is_empty() { Ok(()) } else { Err(format!("repeat: {} of {n} runs failed (runs {})", failed.len(), failed.join(", "))) }
}

// ---------------------------------------------------------------------------------------------
