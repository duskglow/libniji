//! `cargo xtask affected (--list | --run) [--base <ref>] [--files <path>...] [--only <names>]`: list (`--list`) or run
//! (`--run`) only the tests a change can affect (PR-4; owner item: token cost). One of `--list` and `--run` is required:
//! without either the command prints the one-line usage and exits 2 (XTASK-AFFECTED-EXPLICIT; a gate that forgot `--run`
//! listed the selection, ran nothing and exited 0).
//!
//! Compiling the workspace is cheap; the nine thousand tests and the conformance programs are
//! the cost. This command maps the changed files to the tests that can reach them, CONSERVATIVELY:
//! when it cannot tell, it selects more. A missed affected test is a bug; an extra test is only
//! cost. The full two-machine gate (`cargo xtask test`) still runs once at merge.
//!
//! Changed files are names only: `git status --porcelain` (untracked files too) plus
//! `git diff --name-only $(git merge-base HEAD <base>)` (default base `origin/main`, else
//! `main`; the env `AFFECTED_BASE` sets the default for a branch stacked on an unmerged parent). In a tree without git history (the VM role trees: `sync_tree.sh` copies files only) the
//! list comes from `.changed`, which the sync writes from the local checkout. `--files` replaces the
//! git query with an explicit list (used by the unit tests and to
//! ask "what would a change in X select?" without making it).
//!
//! `--run --repeat N` (REPEAT-BUILD-ONCE; a flake check): run 1 is the whole `--run`; runs 2..N rerun only the selected
//! tests, on the products run 1 built (no prechecks, stubs, policy checks, clippy or products build). Each run's
//! result is printed with its number, then `repeat: P of N runs passed`; a failed run fails the command and is named.
//! Run 1 logs to `target/affected.log`, run k to `target/affected.run<k>.log`. A selection escalated to FULL is
//! refused (its `cargo xtask test` builds the products itself): repeat named targets with `--only`.
//!
//! # Rules, in order of precedence
//!
//! 1. ESCALATE TO FULL (everything: the workspace clippy and `cargo xtask test`): `csys/` (but
//!    the assembly sources, rule 6), `crates/abi`, build scripts (`build.rs` at a package root), `Cargo.toml`/`Cargo.lock` (but `fuzz/`'s own
//!    workspace, which selects only `fuzz-check`), the
//!    toolchain file, `xtask/` (but this module, the audit and tool modules, rule 7, and xtask test code: `xtask/tests/`
//!    or a source whose base diff stays inside its trailing `#[cfg(test)]` module, D-X.41), the generated tables and their inputs (`spec/clauses.tsv`, `symbols.tsv`,
//!    `primitives.tsv`, `spec/abi`, `spec/unicode`, `*_gen.rs`, `tables.rs`, `builtin_items.rs`,
//!    `include/`; but the math wiring, coefficients, fits and tables generator, rule 8), the product crates, linker and export lists under `crates/` (AFFECTED-PACKAGING-LD: a packaging script under `tools/deb` is rule 2),
//!    any non-Rust file under a crate's `src/`, and any path this table does not know.
//! 2. DOCS ONLY (`docs/`, `plan/`, `handoff/`, `results/`, top-level `*.md`, `spec/**/*.md`, `spec/behaviour`,
//!    `spec/schedule.tsv`, and the operator tools under the top-level `tools/`): `stubs` (which runs `trace`), the
//!    policy checks and `cargo xtask static`, no tests; but a file that code names as a path (a quoted path on a
//!    non-comment line, e.g. a test's `spec/behaviour/*.glibc.txt` record, `docs/codemap/symbols.tsv`, which this
//!    command reads, or a tool a test runs, `tools/probe/probe`) selects its readers: that test target, the crate's
//!    unit tests, or the xtask tests (unit and `xtask/tests/`) (XTASK-AFFECTED-DOCS-PATHS, D-X.35); a file only
//!    xtask code names selects the xtask tests that read it (`file_readers`, a scan at selection time), not the
//!    whole xtask suite (XTASK-DOC-READERS, D-X.219). A tool a test
//!    reaches without naming it (run by another tool, or found by listing its directory) selects the readers of
//!    the path the test names, through the `TOOL_REACH` table (XTASK-AFFECTED-TOOL-TESTS). A tool that no test
//!    reaches selects no tests.
//! 3. A conformance program (`conformance/c/*.c`): that program, and the tests that name it.
//!    A header `conformance/c/*.h`: the programs that `#include` it (none: every program) and
//!    the tests that name it. `conformance/run.sh` and `conformance/tools`: every conformance program.
//! 4. Rust source of a crate:
//!    * `core`, `boundary`, `legacy`, `math`: NARROWED through a module graph. The changed file
//!      belongs to a top-level module (a file, a directory, or one file of `boundary/src/posix`).
//!      The set of affected modules is its reverse closure over textual references (`m::`, or any
//!      word in a `use` statement; `mod` declarations do not count) across all crates that may use
//!      it. The spec sections of the affected `posix/sNN_*` modules (plus section 0, the
//!      conventions) are the affected sections. A test target, or conformance program, is
//!      selected when it carries one of those sections (file name `sNN_`, `§N`, a clause ID
//!      `sN_...`, a plan row `D-N.`), or references an affected module, or carries no section at
//!      all (then nothing says it is unrelated). A root file (`lib.rs`, `main.rs`) or a module
//!      re-exported with `pub use` is not narrowed.
//!    * every other crate (`kernel`, `rt`, `mem`, `ld`, `native`, ...), a root file:
//!      WIDE: every test target of every crate that depends on it (dev-dependencies included),
//!      directly or not, and every conformance program.
//!    * "Depends" (both bullets, every tier; XTASK-AFFECTED-LOADER): a crate's own dependencies always count; a
//!      dependency's onward edge counts only when that crate's test build compiles a module naming the next crate
//!      (`build_closures`: the features each crate gets in that build, `#[cfg(feature)]`/`any(feature)` module
//!      gates). niji-math takes boundary with `selftest`, and boundary uses niji-ld only in the product-only
//!      `bootstrap`, `ld` and `arch`: a loader change no longer selects niji-math's suites.
//! 5. A test file: that target, and the targets of the crate that name the file (`#[path]`,
//!    `include!`); a file in a support directory of `tests/`: every target that names the
//!    directory. Examples, benches and other crate files: clippy only.
//! 6. An assembly source of csys (`csys/src/**/*.S`): its symbols (`.globl`/`.weak` names and
//!    `niji_` labels) are followed to the Rust files and conformance programs that use them
//!    (declarations in `extern` blocks and C prototypes do not count), and each user is selected
//!    as if it had changed (rules 3 to 5), plus the tests that name the file and clippy of the
//!    crate whose build script compiles csys. Computed on every run from the tree, so it cannot
//!    go stale. FULL when unsure: a new, deleted or generated file, a C source, a macro,
//!    `#include` or `.set` (which can define symbols unseen), a symbol not prefixed `niji_`
//!    (may be exported C ABI), a symbol named by another csys source, a link list, a script or
//!    xtask, or no user at all.
//!    XTASK-PRECHECK-SKIP-ASM-AFFECTED, in the direct tier only (the wide and full tiers are unchanged): an exported
//!    symbol `MACHINE_EXPORTS` does not list selects the targets naming it, the programs calling it and those of its
//!    `spec/symbols.tsv` section (`abi_reach`; FULL when none); a user's trait method selects the module as if it
//!    changed; a symbol named by an xtask step (`XTASK_ASM_STEPS`) selects that command; a file `so.rs` links into
//!    ld.so that no source uses, or used only by `crates/boundary/src/ld/`, adds `LOADER_TARGETS`; an unreadable file
//!    stays FULL and adds the targets naming the file or its `niji_` names (`csys_labels`); `csys/start/*.S` selects
//!    the targets naming it (FULL if none), `csys/owner/owner.S` those and every conformance program (`crt_map`).
//! 7. An xtask audit/report module (`XTASK_AUDITS`: policy, symgap, status, schedule, plants): the
//!    xtask unit tests, clippy, the policy checks and the module's own command.
//!    XTASK-AFFECTED-XTASK (#4684): an xtask tool module off the product path (`XTASK_TOOLS`: the records and view
//!    tools, the source checks of `cargo xtask static`, the bench and report commands): the xtask unit tests, clippy
//!    and `cargo xtask static`. A leaf row of `XTASK_TRAIN` (D-X.262: a generator the product build does not call, the
//!    rust-dylib step) selects its steps (prechecks and commands), the xtask unit tests, clippy and
//!    `cargo xtask static`. The product build and what it calls, the other generators, the test runners and `main.rs`
//!    stay FULL (a `hottext.rs` change also selects the start-up layout tests).
//! 8. XTASK-AFFECTED-MATH (ruling #3188): the math export wiring (`crates/boundary/src/posix/s10_math.tsv`,
//!    `s10_math_gen.rs`, `csys/src/adapter/math_*.c`) selects the math export tests (`Selection::math_exports`: the
//!    `s10_math_gen` module as if changed, every `niji-math` target, every target whose own source names `s10_math`
//!    or `libm` or carries section 10, the conformance programs of section 10 or calling a math export) plus `cargo
//!    xtask math-gen --check`; a coefficient file `crates/math/src/coeffs/<family>.rs` selects the `coeffs` module as if
//!    changed, the same math export tests and `cargo xtask tables --check`. XTASK-AFFECTED-MATH-2 (ruling #3204): a
//!    fit file `crates/math/fits/<name>.fit` selects what a coefficient file selects plus `cargo xtask remez --check
//!    <fit>` (a removed fit: FULL); the tables generator `crates/mathtools/src/tables.rs` selects its own mapping as a
//!    `niji-mathtools` source, what a coefficient file selects, and `cargo xtask tables --check` / `kernel-index
//!    --check`. In every tier but `--tier full`; the other files under `fits/` (the `.py` table scripts, subdirectories),
//!    other generated files and anything else of rule 1 still escalate.
//! 9. XTASK-AFFECTED-LAYOUT, in addition to every rule above and in every tier: a change that can reach `libc.a`
//!    (`Repo::reaches_image`: a source, data file, manifest or build script of a crate the libc product links through
//!    normal dependencies, outside modules compiled only for tests or only under a feature the product does not
//!    enable; csys sources and headers; `crates/libc-so/`; the image tools) selects the start-up layout tests
//!    (`LAYOUT_TESTS`). Their programs link statically against `libc.a`, so growth anywhere in it can move start-up
//!    pages. Not selected for `ld.so`-only code (boundary's `ld` feature), other crates, tests and docs. The same
//!    changes select the image-wide tests (`IMAGE_WIDE_TESTS`: the sandbox tier, where a new system call from
//!    anywhere in `libc.a` kills a program under a server's profile; D-X.240). A change that reaches only `ld.so`,
//!    by the same reading of its manifest (`Repo::loader_only`: boundary's `ld` and `arch`, `crates/ld-so/`),
//!    selects the image-wide tests too, since the loader makes every dynamic program's first system calls, and the
//!    niji-ld products tests that run the built `ld.so` (`Selection::product_tests`).
//! 10. HEADERS-ABI-REGEN, in addition and in every tier: a generator's input or output (`GEN_PRECHECKS`, e.g.
//!     `spec/abi/layouts.tsv` -> `abi-gen --check`, `headers-gen --check`, `stubs`) runs those checks first, in
//!     process; a red one ends the run in seconds, before an escalated FULL run starts. HANDBACK-INLOOP-CHECKS: a run
//!     that escalates to FULL, for any reason, first runs every seconds-long FULL step (`precheck::CHEAP_STEPS`,
//!     `stubs` first) the same way (`prechecks`).
//!
//! TIERS (GATE-TIER, coordinator ruling 10-11): `--tier direct` (the DEFAULT, per-fix gates) applies rule 4 to EVERY
//! crate's non-root module through `Selection::narrow_direct`: the changed module, its one-hop users, the targets
//! naming either (not through hubs or test-support modules), the spec sections of those modules and of the C entries
//! whose bodies name one of them (the products tests reach code only through C entries); no reverse
//! closure, no section 0, no "carries no section". Rules 1-3 and 5-7 (and every escalation to FULL) are unchanged.
//! AFFECTED-LAYOUT-ROWS: a generated entry table (`ENTRY_TABLES`: `crates/abi/src/layout.rs` and its aarch64 twin)
//! whose base diff changes only entries (`entry_change`: every changed line is one `abi-gen` writes for an entry, a
//! literal array length, inside an entry, or a comment; the diff matches the tree) takes the modules NAMING a changed
//! entry (or an entry containing one) as its users instead of the modules naming the table's module; the targets
//! naming a changed entry are selected too. No diff (`git`, or a sync's `.changed.abi`), or any other change: the
//! module's selection, as before. In this tier the image bounded set (D-X.142) then adds no dependents' unit tests
//! for such a change, nor for a file of the crate's `tests/`.
//! `--tier wide` is the rule 4 above; `--tier full` runs everything, as the landing gate (`cargo xtask test`) does.
//! GATE-DEV-NO-FULL (owner, 11-19): in `direct` and `wide` no escalation runs FULL; the CI train runs the FULL gate on
//! the merged tree. Each escalated file selects a bounded set by its class (`TrainClass`: xtask code, the image's
//! bottom layers, generated tables and inputs, build configuration, unknown paths) plus `cargo xtask static` and every
//! cheap FULL step, and the plan prints `FULL: the train's (<file>: <reason>)` where the FULL line was. `bench-rows`
//! (`select_opts`) and `--reverse` attribution still see the escalations as FULL. The classes and why each bounded set
//! catches what a change of its class most likely breaks are the decision record D-X.142
//! (`records/decisions/D-X/D-X.142.toml`); this doc holds the rules: `TrainClass::of` classifies (xtask code; csys,
//! `crates/abi`, the product crates, `crates/native/link`, linker and version lists under `crates/`, `scripts/`; generated tables and
//! inputs; build scripts, manifests, the toolchain and cargo configuration; anything else), `Selection::bounded`
//! selects (`XTASK_TRAIN` per xtask module).
//! GATE-BOUNDED-PARALLEL (same record): a non-FULL run that selects both the xtask tests and the products build runs
//! the xtask unit tests and every xtask target that runs no products (`names_products`) BESIDE the products build when
//! the memory limit holds `SIDE_BY_SIDE_BYTES` (else the products first, then those tests), then the xtask targets that
//! run products, on the fresh products. Each step keeps its own console lines and log; any red step makes the run red.
//! AFFECTED-LAYOUT-ROWS-2 (D-X.176) widens that pair to a bounded run (`run_steps`): the products build, the xtask
//! tests and every crate's test passes are steps; a step starts when the steps it needs have ended (a crate's passes
//! in order, a step that runs products after the products build), up to `step_slots` at a time (one per
//! `STEP_BYTES` of the memory limit and per `STEP_CPUS` free CPUs, at least two; one below `SIDE_BY_SIDE_BYTES`,
//! which is exactly the old order); steps holding a nextest test group never overlap. Output stays in step order.
//! `--replay <records>` checks that the failures of past gates fall inside a tier (`replay`).
//!
//! `--reverse` (XTASK-AFFECTED-REVERSE, attribution for a train gate): given the failed tests (`--failed <id>...` as
//! the summary's `FAILED: <id>` lines name them, or `--failed-from <log>`) and each merged branch's changed files
//! (`--branch <name>=<file-list>`), which branches select each failed test, with the file and rule. It runs the forward
//! selection per branch (`select_tier`) and asks the same membership rule as `replay` (`selects`), so the two
//! directions cannot disagree. A branch that escalates to FULL selects everything and is reported as such (low
//! confidence). JSON on stdout, a summary on stderr; the shape is in `REVERSE_HELP` (`affected --help`).
//!
//! `--only <names>` (red/green runs): exactly the named test targets, `conformance:<program>`,
//! `lib:<crate>` or `xtask`, without stubs, policy checks or clippy; labelled NOT A GATE in the
//! plan and the summary.
//!
//! Always: `stubs`, the policy checks (`purity`, `unsafe-audit`, `csys-audit`), and clippy
//! (`--all-targets --all-features -D warnings`) on every changed crate.
//!
//! Known limit: the module graph follows names, not types. A trait method called without naming
//! its module is not seen; the closure-wide reasons of the narrowed crates are written so that
//! this is rare, but it is the reason the full gate runs once at merge.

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
/// `cargo xtask so` (D-X.34): a reference from one of them is no user of the symbol. `so.rs` names the interpreter's
/// entry (its pre-relocation check) and the targets of its tool-name aliases (`niji_machine_strlen`,
/// VALGRIND-LDSO-SYMBOLS), which its own link checks refuse when they go missing; `gotdata.rs` names the C and
/// assembly objects the release library may read through the GOT (D-X.244).
const STATIC_CHECKERS: &[&str] = &["xtask/src/classed.rs", "xtask/src/gotdata.rs", "xtask/src/jcc.rs", "xtask/src/so.rs"];

/// The layout contracts (D-X.48): the manifest names the csys symbols whose placement it holds, and its checker names
/// them in its unit tests. A csys symbol named here selects `cargo xtask layout-check` on fresh products, not FULL.
const LAYOUT_CONSUMERS: &[&str] = &["layout/contracts.tsv", "xtask/src/layout.rs"];
const LAYOUT_CHECK: &str = "layout-check";

/// AFFECTED-LAYOUT-ROWS: generated tables of entries (one `#[repr]` type per row of `spec/abi/layouts.tsv`, written
/// by `cargo xtask abi-gen`). In the direct tier a change that only adds, removes or changes entries
/// ([`entry_change`]) selects by the changed entries (`Selection::narrow_direct` with the entries), not by the module.
const ENTRY_TABLES: &[&str] = &["crates/abi/src/layout.rs", "crates/abi/src/layout_aarch64.rs"];
/// The directory whose base diff (`git diff -U0`, or the sync's `.changed.abi` in a tree without history) holds
/// [`ENTRY_TABLES`].
const ENTRY_DIFF_DIR: &str = "crates/abi/";

/// XTASK-AFFECTED-LAYOUT: the libc product. The programs of [`LAYOUT_TESTS`] link `-static -nostdlib` against
/// `niji-crt1.o` and `libc.a` only (never `ld.so` or `libm.a`), so what this manifest links is what they measure.
const IMAGE_MANIFEST: &str = "crates/libc-so/Cargo.toml";

/// XTASK-AFFECTED-LAYOUT: the test targets that measure the linked image of a static program rather than one
/// function: the start-up and short-program page-fault bounds, the hot-text range and the start-up `.rodata1` /
/// `.data1` sections (`hot_text_products`), the first allocation's text and metadata pages (`heap_meta_products`)
/// and the `.lbss` placement of `libc.a`'s large tables (`cold_bss_products`). Code or data growth anywhere in
/// `libc.a` can move start-up pages (CI trains 582/583: a libm change pushed two fault bounds over), so every change
/// that reaches the image selects them. They need the products, so `cargo xtask so` runs first, and its end runs
/// every layout contract (`layout::check_products`, D-X.48/D-X.49) as well.
/// `cargo xtask plants` builds a plant whose command names one of them traced (PLANTS-UNGROUPED-MUTANTS).
pub(crate) const LAYOUT_TESTS: &[(&str, &str)] = &[(crate::products_area::PACKAGE, "hot_text_products"), (crate::products_area::PACKAGE, "heap_meta_products"), (crate::products_area::PACKAGE, "cold_bss_products")];

/// Selected by rule 9 with [`LAYOUT_TESTS`], and without them for a change only `ld.so` links: the test targets that
/// hold the whole built library to a bound on what it does rather than test one interface. `sandbox_products` runs
/// start-up and the common paths under a server's seccomp profile, where one new system call from anywhere in
/// `libc.a` or `ld.so` kills the program (D-X.240). They carry no section, and the direct tier selects nothing by
/// that, so the image rule names them. They measure no layout: plants and `run_selects_layout` keep naming only
/// [`LAYOUT_TESTS`].
pub(crate) const IMAGE_WIDE_TESTS: &[(&str, &str)] = &[(crate::products_area::PACKAGE, "sandbox_products")];

/// XTASK-AFFECTED-LAYOUT: xtask sources that shape the image itself (the hot-text grouping, the start-up state
/// move, the archive build). They escalate to FULL anyway; named so the rule says what it covers.
const IMAGE_TOOLS: &[&str] = &["xtask/src/hottext.rs", "xtask/src/coldbss.rs", "xtask/src/so.rs"];

/// The base ref when `--base` is absent: `AFFECTED_BASE` if set and non-empty, else `origin/main`.
fn default_base(env: Option<String>) -> String {
    env.map(|b| b.trim().to_string()).filter(|b| !b.is_empty()).unwrap_or_else(|| "origin/main".to_string())
}

/// XTASK-AFFECTED-EXPLICIT: the one line printed (exit 2) when `affected` is given neither `--list` nor `--run`. There is
/// no default mode: a gate that ran `cargo xtask affected` without `--run` used to list the selection, run nothing and
/// exit 0, a green gate that tested nothing.
pub const USAGE: &str = "usage: cargo xtask affected (--list | --run) [--base <ref>] [--files <path>...] [--only <names>] [--tier direct|wide|full] [--with-exports] [--repeat <n>]  or  affected --replay <records> [--tier direct|wide|full]  or  affected --reverse (--failed <test-id>... | --failed-from <log>) --branch <name>=<file-list>... [--tier direct|wide|full]; --list prints the selection, --run runs it, one of them is required (but with --replay or --reverse); --repeat <n> with --run builds once and runs the tests n times; --help explains --reverse";

/// `affected --help`: the `--reverse` interface (XTASK-AFFECTED-REVERSE), printed after [`USAGE`].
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
    /// `--reverse` (XTASK-AFFECTED-REVERSE) and its inputs: failed test ids, a log to read more from, (branch, list path).
    reverse: bool,
    failed: Vec<String>,
    failed_from: Option<String>,
    branches: Vec<(String, String)>,
    /// `--repeat N` (REPEAT-BUILD-ONCE): run the selection N times, building once.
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
    // D-X.41: the xtask diff describes the base comparison only; a `--files` list is not one (no diff: FULL as before).
    repo.xtask_diff = if o.files.is_some() { None } else { git_xtask_diff(root, &o.base).or(repo.xtask_diff) };
    // AFFECTED-LAYOUT-ROWS: the same for the entry tables (no diff: they select by their module, as before).
    repo.entry_diff = if o.files.is_some() { None } else { git_base_diff(root, &o.base, ENTRY_DIFF_DIR).or(repo.entry_diff) };
    let sel = select_tier(&repo, &files, o.tier);
    Ok((repo, files, sel))
}

/// PLANTS-NO-PRODUCTS-REBUILD: whether the forward command `cargo xtask affected <args>` (`args`: the words after
/// `affected`), run in `root`, selects a start-up layout measurement ([`LAYOUT_TESTS`] or `layout-check`), by the
/// selection the command itself makes. `extra` (a plant's file, which the command sees changed) joins the changed
/// files when they come from the tree. `None` when unsure: an argument it does not take, a mode other than `--run`,
/// an `--only`, `--replay` or `--reverse` run, or no base to compare with.
pub(crate) fn run_selects_layout(root: &Path, args: &[String], extra: &str) -> Option<bool> {
    let o = parse_args(args, default_base(std::env::var("AFFECTED_BASE").ok())).ok()?;
    if o.only.is_some() || o.reverse || o.replay_file.is_some() || o.help || o.mode() != Some(Mode::Run) {
        return None;
    }
    let (_, _, sel) = base_selection(root, &o, Some(extra)).ok()?;
    Some(sel.xtask_cmds.contains(LAYOUT_CHECK) || LAYOUT_TESTS.iter().any(|(k, t)| sel.tests.contains_key(&(k.to_string(), t.to_string()))))
}

/// PLANTS-NO-PRODUCTS-REBUILD: why a change to `path` reaches no product of `cargo xtask so` (`libc.a`, `libc.so.6`,
/// `ld.so`, the crt objects, the utilities), by this command's own map ([`classify`]): a record or view input (read
/// by `cargo xtask static` only), an xtask tool module ([`XTASK_TOOLS`]), audit module ([`XTASK_AUDITS`]) or leaf step
/// module ([`XTASK_TRAIN`]), which their unit tests keep off the product path, or xtask's integration tests. A plant
/// on a leaf step module whose command reads the products uses the products as built. `None`: it may reach one
/// (every other path, `affected.rs` itself included: the layout step of the product build calls it).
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

/// REPEAT-BUILD-ONCE: the most runs one `--repeat` takes (a flake check of 1000 runs fits; a typo of 10^6 does not).
const MAX_REPEAT: usize = 100_000;

/// REPEAT-BUILD-ONCE: the log of run `run` under `target/`: `affected.log` for the first (or only) run, so every reader
/// of that log is unchanged, `affected.run<k>.log` for a later run of `--repeat`.
fn run_log_name(run: usize) -> String {
    if run <= 1 { "affected.log".into() } else { format!("affected.run{run}.log") }
}

/// REPEAT-BUILD-ONCE: whether run `run` builds the products, given that its selection needs them (`needed`): only
/// run 1 does; a later run of `--repeat` tests on the products run 1 built.
fn builds_in_run(run: usize, needed: bool) -> bool {
    needed && run <= 1
}

/// REPEAT-BUILD-ONCE: whether run `run` runs the prechecks, stubs, policy checks and clippy: only run 1 (a later run
/// of `--repeat` is the same tree; they could not give another answer).
fn checks_in_run(run: usize) -> bool {
    run <= 1
}

/// REPEAT-BUILD-ONCE: run a selection once (no `--repeat`: exactly as before) or `repeat` times. Run 1 is the whole
/// `--run` (prechecks, checks, clippy, the products build and the tests); runs 2.. rerun the selected tests on the
/// products run 1 built. Every run's result is printed with its number, then the pass count; any failed run fails the
/// command, naming the runs. A FULL selection is refused: its step is `cargo xtask test`, which builds the products
/// itself, so a repeat would rebuild them every run.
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
