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
//!    and `cargo xtask static`. The product build, its image tools, the generators, the test runners and `main.rs` stay
//!    FULL (a `hottext.rs` change also selects the start-up layout tests).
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
//!    changes select the image-wide tests (`IMAGE_WIDE_TESTS`, RESTRICTED-ENV: the sandbox tier, where a new system
//!    call from anywhere in `libc.a` kills a program under a server's profile).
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

/// Crates whose changes are narrowed through the module graph.
const NARROW: &[&str] = &["niji", "niji-boundary", "niji-legacy", "niji-math"];
/// xtask sources that name csys symbols only to check the csys source or products, from `cargo xtask static` and
/// `cargo xtask so` (D-X.34): a reference from one of them is no user of the symbol. `so.rs` names the interpreter's
/// entry (its pre-relocation check) and the targets of its tool-name aliases (`niji_machine_strlen`,
/// VALGRIND-LDSO-SYMBOLS), which its own link checks refuse when they go missing.
const STATIC_CHECKERS: &[&str] = &["xtask/src/classed.rs", "xtask/src/jcc.rs", "xtask/src/so.rs"];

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

/// RESTRICTED-ENV (D-X.240), selected with [`LAYOUT_TESTS`] by rule 9: the test targets that hold the whole built
/// library to a bound on what it does rather than test one interface. `sandbox_products` runs start-up and the
/// common paths under a server's seccomp profile, where one new system call from anywhere in `libc.a` kills the
/// program. They carry no section, and the direct tier selects nothing by that, so the image rule names them. They
/// measure no layout: plants and `run_selects_layout` keep naming only [`LAYOUT_TESTS`].
pub(crate) const IMAGE_WIDE_TESTS: &[(&str, &str)] = &[(crate::products_area::PACKAGE, "sandbox_products")];

/// XTASK-AFFECTED-LAYOUT: xtask sources that shape the image itself (the hot-text grouping, the start-up state
/// move, the archive build). They escalate to FULL anyway; named so the rule says what it covers.
const IMAGE_TOOLS: &[&str] = &["xtask/src/hottext.rs", "xtask/src/coldbss.rs", "xtask/src/so.rs"];

// ---------------------------------------------------------------------------------------------
// The repository model

struct Crate {
    name: String,
    dir: String,
    deps: BTreeSet<String>,
    /// The package has a library target (`src/lib.rs` or a `[lib]` section). A bin-only package (xtask) has no
    /// `--lib`: its unit tests are those of its bin targets (XTASK-AFFECTED-XTASK-TESTS).
    lib: bool,
}

struct Node {
    krate: String,
    name: String,
    /// `lib.rs`, `main.rs`: the crate root.
    root: bool,
    section: Option<u32>,
    /// GATE-TIER-3: the spec sections the module carries: its `posix/sNN` file name, else its header (`sections_of`).
    hdr: BTreeSet<u32>,
    refs: BTreeSet<Ref>,
    /// The text of the root file (for its `pub use` statements).
    reexports: Vec<BTreeSet<String>>,
    /// The module's source (all its files).
    text: String,
}

struct Target {
    krate: String,
    name: String,
    sections: BTreeSet<u32>,
    refs: BTreeSet<Ref>,
    /// Support directories of `tests/` the target names.
    support: BTreeSet<String>,
    /// Needs the products (`cargo xtask so`).
    products: bool,
    /// Whole text, lower-cased names of conformance programs it mentions are found by `mentions`.
    text: String,
    /// GATE-TIER-3: `text[..own]` is the target's own source (its file, or its directory), without the support files.
    own: usize,
    /// AFFECTED-SELECTION-FOLLOWUPS: the Rust files of its support directories the target compiles (relative paths,
    /// followed from its own source through `#[path]`, `mod` and `include!`: `support_edges`); `None` when that cannot
    /// be told (a target with no Rust support file, or an include this reading does not follow): all of them.
    uses: Option<BTreeSet<String>>,
}

struct Conf {
    name: String,
    sections: BTreeSet<u32>,
    /// The quoted `#include "x"` names of the program.
    includes: BTreeSet<String>,
    /// GATE-TIER-2: the C entry points of the workspace it names (keys of `Repo::entries`).
    calls: BTreeSet<String>,
}

/// GATE-TIER-2: one Rust definition of a C entry point (`extern "C" fn name`): the module that defines it and the
/// modules its body names. A conformance program is C, so naming-based reach never finds it; it is reached through
/// the entry points it calls instead.
struct Entry {
    node: usize,
    refs: BTreeSet<Ref>,
}

/// A source file of the C layer (`csys/src`).
struct CsysFile {
    /// `@generated` (by `cargo xtask csys-gen`): its check runs only in the full gate.
    generated: bool,
    /// The symbols it defines (see `csys_symbols`); `None`: unmappable.
    symbols: Option<Vec<String>>,
    /// XTASK-PRECHECK-SKIP-ASM-AFFECTED: the `niji_` names it labels or declares global (`csys_labels`), read even
    /// when `symbols` is `None`: an unmappable file still selects the tests that name them (its FULL stays).
    labels: Vec<String>,
}

/// One occurrence of a csys symbol outside comments: the file (relative, `/`) and whether the
/// line only declares it (an `extern` block entry or a C prototype).
struct SymRef {
    file: String,
    decl: bool,
}

pub struct Repo {
    crates: Vec<Crate>,
    /// GATE-TIER-3: the files of the `tests/` support directories some target names (path -> text).
    support_texts: BTreeMap<String, String>,
    /// SELECT-CORE-SUPPORT-HELPER: every Rust file of the `tests/` support directories some target names (relative
    /// paths), used or not: such a file that no target compiles selects none of its crate's targets (`support_users`).
    support_rust: BTreeSet<String>,
    /// Transitive dependencies per crate name (dev-dependencies included).
    closure: BTreeMap<String, BTreeSet<String>>,
    nodes: Vec<Node>,
    targets: Vec<Target>,
    conf: Vec<Conf>,
    /// Modules named by at least a sixth of all modules (indexes into `nodes`).
    hubs: BTreeSet<usize>,
    /// Modules declared only under `#[cfg(feature = "selftest")]` / `#[cfg(test)]` in their crate root, `(crate, module)`:
    /// never in a product (derived from the source by `test_only_modules`).
    test_only: BTreeSet<(String, String)>,
    /// `csys/src/...` path -> its symbols.
    csys: BTreeMap<String, CsysFile>,
    /// GATE-TIER-2: C symbol -> its Rust definitions (`entries_of`), plus the csys-defined symbols that
    /// `docs/codemap/symbols.tsv` maps to a Rust entry (`printf` -> `niji_vfprintf4`).
    entries: BTreeMap<String, Vec<Entry>>,
    /// GATE-TIER-2: modules named by the bodies of at least a sixth of all entries (`stdio`, `conv`, `ret`, ...): like
    /// `hubs`, an entry reaches a change through them only when they changed themselves.
    entry_hubs: BTreeSet<usize>,
    /// csys symbol -> its occurrences in the repository's sources and link inputs.
    csys_refs: BTreeMap<String, Vec<SymRef>>,
    /// TOOLS-7 (3): `git diff -U0` of `csys/include/` against the base, which the sync writes to `.changed.hdr` (a VM
    /// tree has no history). `None`: not available, so a changed header is not mapped (FULL).
    hdr_diff: Option<String>,
    /// XTASK-PRECHECK-SKIP-ASM-AFFECTED: the exported C symbols of `spec/symbols.tsv` -> their spec section.
    abi_sections: BTreeMap<String, u32>,
    /// XTASK-AFFECTED-MATH-2: the fit files in the tree (`crates/math/fits/<name>.fit`). A changed fit that is not
    /// here was removed, and `cargo xtask remez --check` cannot check it: FULL.
    fits: BTreeSet<String>,
    /// XTASK-AFFECTED-DOCS-PATHS: the xtask sources (path, text) that may read a documentation file; this command's own
    /// unit tests are left out (they name made-up paths, not files they read). XTASK-AFFECTED-TOOL-TESTS: with the
    /// integration tests under `xtask/tests/`.
    xtask_texts: Vec<(String, String)>,
    /// XTASK-AFFECTED-EXAMPLES: the crates' example programs, `<crate dir>/examples/<name>.rs` (path, text): which
    /// example a file of a module directory `examples/<d>/` belongs to (`example_steps`).
    examples: Vec<(String, String)>,
    /// XTASK-AFFECTED-XTASK-TESTS (D-X.41): `git diff -U0` of `xtask/` against the base (from git, else the file
    /// `.changed.xtask` a sync may write). `None`: no diff, so a changed xtask source cannot be shown to touch only
    /// its test module (FULL, as before).
    xtask_diff: Option<String>,
    /// AFFECTED-LAYOUT-ROWS: `git diff -U0` of [`ENTRY_DIFF_DIR`] against the base (from git, else the file
    /// `.changed.abi` a sync may write). `None`: no diff, so a changed entry table selects by its module, as before.
    entry_diff: Option<String>,
    /// AFFECTED-LAYOUT-ROWS: the current text of each [`ENTRY_TABLES`] file present in the tree.
    entry_texts: BTreeMap<String, String>,
    /// XTASK-AFFECTED-LAYOUT: what `libc.a` links (`image_of`, from the manifests and crate roots).
    image: Image,
}

/// The symbols an assembly source of csys defines: the `.globl`/`.global`/`.weak` names and every
/// label at column 0 that starts with `niji_`. `None` when the file can define symbols this
/// reading does not see (a macro, `#define`, `#include`, `.set`/`.equ`): unmappable. A one-line `.symver a, name@VER` alias is mapped (it defines `a` and `name`).
/// C sources are not read (definitions behind macros and multi-line declarators need the
/// compiler to be sure): `None`.
/// XTASK-PRECHECK-SKIP-ASM-AFFECTED: the `niji_` names an assembly source labels at column 0 or names in a
/// `.globl`/`.global`/`.weak`/`.hidden` line, whatever else it holds (macros, includes): the names a test can use to
/// reach it even when `csys_symbols` cannot map the file.
fn csys_labels(text: &str) -> Vec<String> {
    let mut out: BTreeSet<String> = BTreeSet::new();
    for l in text.lines() {
        let t = l.trim_start();
        let first = t.split([' ', '\t']).next().unwrap_or("");
        let names: Vec<&str> = if matches!(first, ".globl" | ".global" | ".weak" | ".hidden") {
            t[first.len()..].split(',').map(str::trim).collect()
        } else if l.starts_with("niji_") {
            l.split_once(':').map(|(x, _)| x).into_iter().collect()
        } else {
            continue;
        };
        out.extend(names.into_iter().filter(|n| n.starts_with("niji_") && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')).map(str::to_string));
    }
    out.into_iter().collect()
}

fn csys_symbols(path: &str, text: &str) -> Option<Vec<String>> {
    if !path.ends_with(".S") {
        return None;
    }
    let mut out = Vec::new();
    let mut in_macro = false;
    for l in text.lines() {
        let t = l.trim_start();
        let first = t.split([' ', '\t']).next().unwrap_or("");
        // CLASSED-SLOT-INFRA (D-4.53): a `.macro` body that declares nothing global and labels only `.L` locals defines no
        // symbol where it is written (its expansions are read where they occur); a `#define` of an upper-case name to a
        // number literal renames nothing. Anything else in either stays unmappable.
        if in_macro {
            let label = l.split_once(':').is_some_and(|(x, _)| !x.is_empty() && !x.starts_with(".L") && !x.contains([' ', '\t']));
            if first == ".endm" {
                in_macro = false;
            } else if label || matches!(first, ".macro" | ".globl" | ".global" | ".weak" | ".symver" | ".set" | ".equ" | ".equiv" | "#define" | "#include") {
                return None;
            }
            continue;
        }
        if first == ".macro" {
            in_macro = true;
            continue;
        }
        if first == "#define" {
            let mut w = t[first.len()..].split_whitespace();
            let name_ok = w.next().is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_'));
            let value_ok = w.next().is_some_and(|v| v.bytes().all(|b| b.is_ascii_hexdigit() || b == b'x')) && w.next().is_none();
            if name_ok && value_ok {
                continue;
            }
            return None;
        }
        if matches!(first, ".macro" | "#define" | "#include" | ".set" | ".equ" | ".equiv" | ".include" | ".irp" | ".rept") {
            return None;
        }
        if first == ".symver" {
            // TOOLS-9: a one-line alias `.symver <local>, <name>@<VERSION>` (also `@@`) defines `<name>` (the exported
            // symbol, the one tests and users refer to) and `<local>`. Any other shape stays unmappable.
            let args = t[first.len()..].trim();
            let (local, versioned) = args.split_once(',')?;
            let (local, versioned) = (local.trim(), versioned.trim());
            let name = versioned.split('@').next().unwrap_or("");
            if local.is_empty() || name.is_empty() || !versioned.contains('@') || versioned.contains([' ', '\t', ',']) || local.contains([' ', '\t']) {
                return None;
            }
            out.push(local.to_string());
            out.push(name.to_string());
            continue;
        }
        if let Some(rest) = t.strip_prefix(".globl").or_else(|| t.strip_prefix(".global")).or_else(|| t.strip_prefix(".weak")) {
            out.extend(rest.split([' ', '\t', ',']).filter(|w| !w.is_empty()).map(String::from));
        } else if l.starts_with("niji_")
            && let Some((label, _)) = l.split_once(':') {
                out.push(label.trim().to_string());
            }
    }
    out.sort();
    out.dedup();
    Some(out)
}

/// AFFECTED-SELECTION-FOLLOWUPS: the csys symbols `sym_refs` looks for, with a prefilter in front of the hash: the
/// first bytes and the lengths the symbols have. Most words of the scanned files (`let`, `self`, `u8`, ...) fail one
/// of the two bit tests and are never hashed.
struct SymSet<'a> {
    set: HashSet<&'a str>,
    /// Bit `b` of word `b / 64`: some symbol starts with byte `b`.
    first: [u64; 4],
    /// Bit `n`: some symbol is `n` bytes long (bit 127: 127 bytes or more).
    lens: u128,
}

impl<'a> SymSet<'a> {
    fn new(set: HashSet<&'a str>) -> SymSet<'a> {
        let (mut first, mut lens) = ([0u64; 4], 0u128);
        for s in &set {
            if let Some(&b) = s.as_bytes().first() {
                first[usize::from(b >> 6)] |= 1 << (b & 63);
            }
            lens |= 1 << s.len().min(127);
        }
        SymSet { set, first, lens }
    }

    fn contains(&self, w: &str) -> bool {
        let Some(&b) = w.as_bytes().first() else { return false };
        self.first[usize::from(b >> 6)] & (1 << (b & 63)) != 0 && self.lens & (1 << w.len().min(127)) != 0 && self.set.contains(w)
    }
}

/// The occurrences of `symbols` in `text` (file `rel`), skipping comment lines.
fn sym_refs(rel: &str, text: &str, symbols: &SymSet<'_>, out: &mut BTreeMap<String, Vec<SymRef>>) {
    let code = rel.ends_with(".rs") || rel.ends_with(".c") || rel.ends_with(".h") || rel.ends_with(".S");
    for l in text.lines() {
        let t = l.trim();
        if code && (t.starts_with("//") || t.starts_with("/*") || t.starts_with('*') || (rel.ends_with(".S") && t.starts_with('#') && !t.starts_with("#include"))) {
            continue;
        }
        for w in t.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).filter(|w| symbols.contains(w)) {
            // `fn name(...);` in an extern block, or a C prototype, or a C `extern` object declaration
            // (`extern unsigned char name;`, XTASK-PRECHECK-SKIP-ASM-AFFECTED): a declaration, not a use.
            let c_object = !rel.ends_with(".rs") && t.starts_with("extern ") && !t.contains('(') && t.trim_end_matches(';').trim_end().ends_with(w);
            let decl = code && t.ends_with(';') && !t.contains('=') && !t.contains('{') && (t.contains(&format!("fn {w}(")) || (!rel.ends_with(".rs") && t.contains(&format!("{w}("))) || t.contains(&format!("static {w}:")) || t.contains(&format!("static mut {w}:")) || c_object);
            out.entry(w.to_string()).or_default().push(SymRef { file: rel.to_string(), decl });
        }
    }
}

fn read(path: &Path) -> String {
    fs::read(path).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default()
}

fn sorted_dir(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = fs::read_dir(dir).map(|rd| rd.flatten().map(|e| e.path()).collect()).unwrap_or_default();
    v.sort();
    v
}

pub(crate) fn files_under(dir: &Path, exts: &[&str], out: &mut Vec<PathBuf>) {
    for p in sorted_dir(dir) {
        if p.is_dir() {
            files_under(&p, exts, out);
        } else if p.extension().and_then(|e| e.to_str()).is_some_and(|e| exts.contains(&e)) {
            out.push(p);
        }
    }
}

fn parse_manifest(text: &str) -> (String, BTreeSet<String>) {
    let mut name = String::new();
    let mut deps = BTreeSet::new();
    let mut section = String::new();
    for line in text.lines() {
        let l = line.trim();
        if let Some(h) = l.strip_prefix('[') {
            section = h.trim_end_matches(']').trim_matches('[').to_string();
            // `[dependencies.foo]`
            for prefix in ["dependencies.", "dev-dependencies.", "build-dependencies."] {
                if let Some(d) = section.strip_prefix(prefix) {
                    deps.insert(d.to_string());
                }
            }
            continue;
        }
        if section == "package" {
            if let Some(rest) = l.strip_prefix("name")
                && let Some(v) = rest.trim_start().strip_prefix('=') {
                    name = v.trim().trim_matches('\u{22}').to_string();
                }
        } else if section.ends_with("dependencies") {
            let Some((key, value)) = l.split_once('=') else { continue };
            let key = key.trim();
            if key.is_empty() || key.starts_with('#') || !key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') {
                continue;
            }
            match value.split_once("package") {
                Some((_, p)) if p.trim_start().starts_with('=') => {
                    deps.insert(p.split('\u{22}').nth(1).unwrap_or(key).to_string());
                }
                _ => {
                    deps.insert(key.to_string());
                }
            }
        }
    }
    (name, deps)
}

/// The leading comment block of a Rust or C file (its declared subject), at most 60 lines.
fn header_of(text: &str) -> String {
    let mut out = String::new();
    let mut in_block = false;
    for line in text.lines().take(60) {
        let t = line.trim_start();
        let comment = in_block || t.is_empty() || t.starts_with("//") || t.starts_with("/*") || t.starts_with('*') || t.starts_with("#!") || t.starts_with("#[");
        if !comment {
            break;
        }
        if t.starts_with("/*") && !t.contains("*/") {
            in_block = true;
        }
        if t.contains("*/") {
            in_block = false;
        }
        out.push_str(line);
        out.push('\n');
    }
    out
}

/// Spec sections of a test or program: its `sNN_` file-name prefix if it has one; otherwise the
/// ones its header names (`§N`, clause IDs `sN_<digit>`, plan rows `D-N.`). Mentions further down
/// a file (a comment about another section) do not make it a test of that section.
fn sections_of(file_name: &str, text: &str) -> BTreeSet<u32> {
    let by_name = sections_of_text(file_name, "");
    if by_name.is_empty() { sections_of_text("", &header_of(text)) } else { by_name }
}

/// Spec sections a file name or text carries: `sNN_` prefix, `§N`, clause IDs `sN_<digit>`, plan
/// rows `D-N.`.
fn sections_of_text(file_name: &str, text: &str) -> BTreeSet<u32> {
    let mut out = BTreeSet::new();
    let num = |s: &str| -> Option<u32> {
        let d: String = s.chars().take_while(char::is_ascii_digit).collect();
        d.parse().ok()
    };
    if let Some(r) = file_name.strip_prefix('s') {
        let digits = r.bytes().take_while(u8::is_ascii_digit).count();
        if digits > 0 && r[digits..].starts_with('_')
            && let Ok(n) = r[..digits].parse() {
                out.insert(n);
            }
    }
    for part in text.split('§').skip(1) {
        if let Some(n) = num(part) {
            out.insert(n);
        }
    }
    let b = text.as_bytes();
    for (i, &c) in b.iter().enumerate() {
        let boundary = i == 0 || !(b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_');
        if !boundary {
            continue;
        }
        if c == b's' {
            let rest = &text[i + 1..];
            let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
            if digits > 0 && rest.as_bytes().get(digits) == Some(&b'_') && rest.as_bytes().get(digits + 1).is_some_and(u8::is_ascii_digit)
                && let Ok(n) = rest[..digits].parse() {
                    out.insert(n);
                }
        } else if c == b'D' && text[i..].starts_with("D-") {
            let rest = &text[i + 2..];
            let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
            if digits > 0 && rest.as_bytes().get(digits) == Some(&b'.')
                && let Ok(n) = rest[..digits].parse() {
                    out.insert(n);
                }
        }
    }
    out
}

/// A reference to a module: the crate it names (`None`: the crate the text is in, or not
/// determined) and the module (the path segment after the crate).
type Ref = (Option<String>, String);

#[derive(Debug, PartialEq, Clone, Copy)]
enum Tok<'a> {
    Id(&'a str),
    Sep,
    Open,
    Close,
    Comma,
    Semi,
    Star,
}

/// The tokens of a text, line by line (a `//` line has none). Lines are tokenised on their own, so the tokens of texts
/// joined with `\n` are the tokens of each text, one after the other (what [`refs_closed`] relies on).
fn tokens(text: &str) -> Vec<Tok<'_>> {
    let mut out = Vec::new();
    for line in text.lines() {
        if line.trim_start().starts_with("//") {
            continue;
        }
        let b = line.as_bytes();
        let mut i = 0;
        while i < b.len() {
            let c = b[i];
            if c.is_ascii_alphabetic() || c == b'_' {
                let s = i;
                while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                    i += 1;
                }
                out.push(Tok::Id(&line[s..i]));
                continue;
            }
            match c {
                b':' if b.get(i + 1) == Some(&b':') => {
                    out.push(Tok::Sep);
                    i += 1;
                }
                b'{' => out.push(Tok::Open),
                b'}' => out.push(Tok::Close),
                b',' => out.push(Tok::Comma),
                b';' => out.push(Tok::Semi),
                b'*' => out.push(Tok::Star),
                _ => {}
            }
            i += 1;
        }
    }
    out
}

/// Module references of a Rust text. A path rooted at a crate's library name names that crate's
/// module (its second segment); `crate`, `self`, `super` and a bare root name a module of the
/// crate the text is in; paths into `std`, `core` and `alloc` are not ours. In a `use` tree every
/// path is resolved the same way (`use niji::{printf, fs::dir}` names `printf` and `fs`). A
/// `mod` declaration is not a reference. `aliases` maps library names to package names.
fn refs_of(text: &str, aliases: &BTreeMap<String, String>) -> BTreeSet<Ref> {
    refs_closed(text, aliases).0
}

/// [`refs_of`], and whether the text is CLOSED: it neither starts nor ends with a `::`, and the reading below ends
/// exactly at its last token with every `use` tree ended by its `;` (no `use`, `mod`, `as` or path is cut off by the
/// end of the text). Every look-ahead of a closed text stays inside it except one, whether the token after its last
/// one is a `::`, and the next closed text does not start with one; its only look-back is whether its first token
/// follows a `::`, and the closed text before it does not end with one. So the references of closed texts joined
/// with `\n` (whose tokens are theirs one after the other, see [`tokens`]) are the union of theirs: `Repo::load` reads
/// a support file shared by many test targets once (AFFECTED-TESTS-ONE-LOAD, D-X.160) and reads a target whole as before when
/// any of its parts is not closed.
fn refs_closed<'t, 'k>(text: &'t str, aliases: &'k BTreeMap<String, String>) -> (BTreeSet<Ref>, bool) {
    let toks = tokens(text);
    let mut out: BTreeSet<(Option<&'k str>, &'t str)> = BTreeSet::new();
    let mut record = |path: &[&'t str]| {
        let Some(&root) = path.first() else { return };
        if matches!(root, "std" | "core" | "alloc" | "*") {
            return;
        }
        if let Some(krate) = aliases.get(root) {
            if let Some(&m) = path.get(1)
                && m != "*" {
                    out.insert((Some(krate.as_str()), m));
                }
        } else if matches!(root, "crate" | "self" | "super") {
            if let Some(&m) = path.get(1)
                && m != "*" {
                    out.insert((None, m));
                }
        } else {
            out.insert((None, root));
        }
    };
    let mut cut = false;
    let mut i = 0;
    while i < toks.len() {
        match toks[i] {
            Tok::Id("use") => {
                // The use tree up to its `;`.
                let mut prefixes: Vec<Vec<&str>> = vec![Vec::new()];
                let mut cur: Vec<&str> = Vec::new();
                let mut ended = false;
                i += 1;
                while i < toks.len() {
                    match toks[i] {
                        Tok::Id("as") => {
                            i += 1; // the alias
                        }
                        Tok::Id(w) => cur.push(w),
                        Tok::Star => cur.push("*"),
                        Tok::Sep => {}
                        Tok::Open => {
                            let mut p = prefixes.last().cloned().unwrap_or_default();
                            p.append(&mut cur);
                            prefixes.push(p);
                        }
                        Tok::Comma | Tok::Close | Tok::Semi => {
                            if !cur.is_empty() {
                                let mut full = prefixes.last().cloned().unwrap_or_default();
                                full.append(&mut cur);
                                record(&full);
                            }
                            if toks[i] == Tok::Close && prefixes.len() > 1 {
                                prefixes.pop();
                            }
                            if toks[i] == Tok::Semi {
                                ended = true;
                                break;
                            }
                        }
                    }
                    i += 1;
                }
                cut |= !ended;
            }
            Tok::Id("mod") => {
                i += 2; // the name
            }
            Tok::Id(_) if i > 0 && toks[i - 1] == Tok::Sep => {
                i += 1; // not the start of a path
            }
            Tok::Id(_) => {
                let mut path = Vec::new();
                let mut j = i;
                while let Some(&Tok::Id(w)) = toks.get(j) {
                    path.push(w);
                    if toks.get(j + 1) == Some(&Tok::Sep) {
                        j += 2;
                    } else {
                        break;
                    }
                }
                if path.len() > 1 {
                    record(&path);
                }
                i = j.max(i) + 1;
            }
            _ => i += 1,
        }
    }
    let closed = !cut && i == toks.len() && toks.first() != Some(&Tok::Sep) && toks.last() != Some(&Tok::Sep);
    (out.into_iter().map(|(k, m)| (k.map(String::from), m.to_string())).collect(), closed)
}

/// The identifiers of each `pub use` statement.
fn reexports_of(text: &str) -> Vec<BTreeSet<String>> {
    let mut out = Vec::new();
    let mut cur: Option<String> = None;
    for line in text.lines() {
        let t = line.trim();
        if cur.is_none() && (t.starts_with("pub use ") || t.starts_with("pub(crate) use ")) {
            cur = Some(String::new());
        }
        if let Some(s) = cur.as_mut() {
            s.push_str(t);
            s.push(' ');
            if t.contains(';') {
                let words: BTreeSet<String> = s.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '*')).filter(|w| !w.is_empty()).map(String::from).collect();
                out.push(words);
                cur = None;
            }
        }
    }
    out
}

/// GATE-TIER-2: the C entry points a module's text defines (`extern "C" fn name`, `extern "C-unwind" fn name`) and the
/// references of each body (the `fn` line to the first `}` line at its indentation; a one-line body is that line).
fn entries_of(text: &str, aliases: &BTreeMap<String, String>) -> Vec<(String, BTreeSet<Ref>)> {
    let lines: Vec<&str> = text.lines().collect();
    let indent = |l: &str| l.len() - l.trim_start().len();
    let mut out = Vec::new();
    for (i, l) in lines.iter().enumerate() {
        let t = l.trim_start();
        if t.starts_with("//") {
            continue;
        }
        let Some(k) = t.find("extern \"C").and_then(|k| t[k..].find(" fn ").map(|f| k + f + 4)) else { continue };
        let name: String = t[k..].chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
        if name.is_empty() || t.trim_end().ends_with(';') {
            continue;
        }
        let mut end = i;
        if !(t.trim_end().ends_with('}') && t.contains('{')) {
            end = lines.iter().enumerate().skip(i + 1).find(|(_, m)| !m.trim().is_empty() && indent(m) <= indent(l) && m.trim_start().starts_with('}')).map_or(lines.len() - 1, |(e, _)| e);
        }
        out.push((name, refs_of(&lines[i..=end].join("\n"), aliases)));
    }
    out
}

/// GATE-TIER-2: the identifiers of a C text (comments are not removed: a name in a comment over-selects, never misses).
fn c_words(text: &str) -> BTreeSet<&str> {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).filter(|w| w.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')).collect()
}

/// The modules a crate root declares only under `#[cfg(feature = "selftest")]` or `#[cfg(test)]` (the cfg line, then
/// `[pub] mod name;` or `mod name {`).
fn test_only_modules(nodes: &[Node]) -> BTreeSet<(String, String)> {
    let mut out = BTreeSet::new();
    for n in nodes.iter().filter(|n| n.root) {
        let mut cfg = false;
        for l in n.text.lines().map(str::trim) {
            if l.starts_with("#[cfg(") {
                cfg = l.contains("feature = \"selftest\"") || l == "#[cfg(test)]";
                continue;
            }
            if l.starts_with("#[") || l.is_empty() {
                continue;
            }
            if cfg {
                let rest = l.strip_prefix("pub ").unwrap_or(l);
                if let Some(m) = rest.strip_prefix("mod ") {
                    out.insert((n.krate.clone(), m.trim_end_matches([';', '{', ' ']).to_string()));
                }
            }
            cfg = false;
        }
    }
    out
}

/// XTASK-AFFECTED-LAYOUT: what `libc.a` links.
#[derive(Default)]
struct Image {
    /// The directories of the crates linked into `libc.a`: the normal dependencies of [`IMAGE_MANIFEST`], transitively
    /// (dev and build dependencies never reach the archive).
    dirs: BTreeSet<String>,
    /// `(crate, module)` that a crate root declares only under `#[cfg(feature = "X")]` for a feature the libc
    /// product does not enable (boundary's `ld` modules: the interpreter's start, built into `ld.so` only).
    off: BTreeSet<(String, String)>,
    /// AFFECTED-SELECTION-FOLLOWUPS: the modules of `off` that the ld.so product ([`LDSO_MANIFEST`]) compiles.
    ldso: BTreeSet<(String, String)>,
}

/// The normal dependencies of a manifest (`[dependencies]`, `[target.*.dependencies]`; not dev or build) and the
/// features each edge enables: `Some` for an inline `features = [...]` or none, `None` when the edge can enable
/// features this reading does not see (`workspace = true`, a `[dependencies.<name>]` table).
fn link_deps(text: &str) -> BTreeMap<String, Option<BTreeSet<String>>> {
    dep_edges(text, "dependencies", None)
}

/// The edges of one dependency table `kind` (`dependencies`, `dev-dependencies`, `workspace.dependencies`; the
/// `[target.*.<kind>]` tables too) and the features each enables, as [`link_deps`]. XTASK-AFFECTED-LOADER: with `ws`
/// (the root manifest's `workspace.dependencies`), a `workspace = true` edge enables its own list plus the workspace
/// entry's, `None` when that entry is unknown.
fn dep_edges(text: &str, kind: &str, ws: Option<&BTreeMap<String, Option<BTreeSet<String>>>>) -> BTreeMap<String, Option<BTreeSet<String>>> {
    let mut out: BTreeMap<String, Option<BTreeSet<String>>> = BTreeMap::new();
    let mut section = String::new();
    for line in text.lines() {
        let l = line.trim();
        if let Some(h) = l.strip_prefix('[') {
            section = h.trim_end_matches(']').trim_matches('[').to_string();
            if let Some(d) = section.strip_prefix(&format!("{kind}.")) {
                out.insert(d.to_string(), None);
            }
            continue;
        }
        if !(section == kind || (section.starts_with("target.") && section.ends_with(&format!(".{kind}")))) {
            continue;
        }
        let Some((key, value)) = l.split_once('=') else { continue };
        let key = key.trim();
        if key.is_empty() || key.starts_with('#') || !key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') {
            continue;
        }
        let name = match value.split_once("package") {
            Some((_, p)) if p.trim_start().starts_with('=') => p.split('\u{22}').nth(1).unwrap_or(key).to_string(),
            _ => key.to_string(),
        };
        let list = value.match_indices("features").find_map(|(i, _)| value[i + "features".len()..].trim_start().strip_prefix('=')?.trim_start().strip_prefix('[')?.split_once(']').map(|(l, _)| l));
        let own: BTreeSet<String> = list.unwrap_or_default().split('\u{22}').skip(1).step_by(2).map(String::from).collect();
        let feats: Option<BTreeSet<String>> = match (value.contains("workspace"), ws) {
            (false, _) => Some(own),
            (true, Some(ws)) => ws.get(&name).cloned().flatten().map(|w| w.into_iter().chain(own).collect()),
            (true, None) => None,
        };
        let slot = out.entry(name).or_insert_with(|| Some(BTreeSet::new()));
        match (slot.as_mut(), feats) {
            (Some(s), Some(f)) => s.extend(f),
            _ => *slot = None,
        }
    }
    out
}

/// The features a manifest's `[features]` table turns on for `enabled` (plus `default`), followed through the table;
/// another crate's features (`crate/feature`, `dep:`) are left out.
fn features_on(manifest: &str, enabled: &BTreeSet<String>) -> BTreeSet<String> {
    let mut table: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut section = "";
    for l in manifest.lines().map(str::trim) {
        if l.starts_with('[') {
            section = l;
            continue;
        }
        if section == "[features]"
            && let Some((k, v)) = l.split_once('=') {
                table.insert(k.trim().to_string(), v.split('\u{22}').skip(1).step_by(2).map(String::from).collect());
            }
    }
    let mut on: BTreeSet<String> = enabled.iter().cloned().chain(std::iter::once("default".to_string())).collect();
    let mut stack: Vec<String> = on.iter().cloned().collect();
    while let Some(f) = stack.pop() {
        for g in table.get(&f).into_iter().flatten().filter(|g| !g.contains('/') && !g.starts_with("dep:")) {
            if on.insert(g.clone()) {
                stack.push(g.clone());
            }
        }
    }
    on
}

/// The modules a crate root declares under exactly `#[cfg(feature = "X")]`, `(X, module)`. Any other cfg (`any(..)`,
/// stacked attributes) is not read: the module counts as linked.
fn feature_gated_modules(root_text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut gate: Option<&str> = None;
    for l in root_text.lines().map(str::trim) {
        if let Some(rest) = l.strip_prefix("#[cfg(feature = \u{22}") {
            gate = if gate.is_none() { rest.strip_suffix("\u{22})]") } else { None };
            continue;
        }
        if l.starts_with("#[cfg") {
            gate = None;
            continue;
        }
        if l.starts_with("#[") || l.starts_with("//") || l.is_empty() {
            continue;
        }
        if let Some(f) = gate
            && let Some(m) = l.strip_prefix("pub ").unwrap_or(l).strip_prefix("mod ") {
                out.push((f.to_string(), m.trim_end_matches([';', '{', ' ']).to_string()));
            }
        gate = None;
    }
    out
}

/// XTASK-AFFECTED-LAYOUT: the crates `libc.a` links and their modules left out by feature (`Image`).
fn image_of(root: &Path, crates: &[Crate], nodes: &[Node]) -> Image {
    let mut img = Image::default();
    let mut feats: BTreeMap<String, Option<BTreeSet<String>>> = BTreeMap::new();
    let mut stack: Vec<(String, Option<BTreeSet<String>>)> = link_deps(&read(&root.join(IMAGE_MANIFEST))).into_iter().collect();
    while let Some((name, f)) = stack.pop() {
        let Some(c) = crates.iter().find(|c| c.name == name) else { continue };
        let slot = feats.entry(name.clone()).or_insert_with(|| Some(BTreeSet::new()));
        match (slot.as_mut(), f) {
            (Some(s), Some(f)) => s.extend(f),
            _ => *slot = None,
        }
        if img.dirs.insert(c.dir.clone()) {
            stack.extend(link_deps(&read(&root.join(&c.dir).join("Cargo.toml"))));
        }
    }
    for c in crates.iter().filter(|c| img.dirs.contains(&c.dir)) {
        let Some(Some(enabled)) = feats.get(&c.name) else { continue };
        let on = features_on(&read(&root.join(&c.dir).join("Cargo.toml")), enabled);
        for n in nodes.iter().filter(|n| n.root && n.krate == c.name) {
            img.off.extend(feature_gated_modules(&n.text).into_iter().filter(|(x, _)| !on.contains(x)).map(|(_, m)| (c.name.clone(), m)));
        }
    }
    // AFFECTED-SELECTION-FOLLOWUPS: of those, the modules the ld.so product compiles (gated on a feature its edge
    // enables): boundary's `ld` and `arch`. An edge whose features cannot be read counts every module it leaves out.
    for (name, f) in link_deps(&read(&root.join(LDSO_MANIFEST))) {
        let Some(c) = crates.iter().find(|c| c.name == name) else { continue };
        let on = f.map(|f| features_on(&read(&root.join(&c.dir).join("Cargo.toml")), &f));
        for n in nodes.iter().filter(|n| n.root && n.krate == c.name) {
            for (gates, m) in module_gates(&n.text) {
                let key = (c.name.clone(), m);
                if img.off.contains(&key) && on.as_ref().is_none_or(|on| !on.is_disjoint(&gates)) {
                    img.ldso.insert(key);
                }
            }
        }
    }
    img
}

/// AFFECTED-SELECTION-FOLLOWUPS: the ld.so product: the dependencies it builds and the features it enables on them.
const LDSO_MANIFEST: &str = "crates/ld-so/Cargo.toml";

/// AFFECTED-SELECTION-FOLLOWUPS: the crate whose products tests run the built `ld.so` (from the products directory). A
/// module only the ld.so product compiles ([`Image::ldso`]) is reached by none of them through names or dependencies
/// (niji-ld is a dependency of boundary, not a dependent), so its change selects them all: every program they run
/// starts through it.
const LDSO_TEST_CRATE: &str = "niji-ld";

/// XTASK-AFFECTED-LOADER: the features `affected --run` adds to every crate's test build (its second pass).
const RUN_FEATURES: &[(&str, &[&str])] = &[("niji-boundary", &["export", "selftest"])];

/// XTASK-AFFECTED-LOADER: the modules a crate root declares under `#[cfg(feature = "X")]` or
/// `#[cfg(any(feature = "X", feature = "Y", ...))]`, with the features any of which compiles them in. Any other cfg
/// (`all`, `not`, stacked attributes) is not read: the module counts as compiled.
fn module_gates(root_text: &str) -> Vec<(BTreeSet<String>, String)> {
    let mut out = Vec::new();
    // Some(Some(features)): the next item is gated on any of them; Some(None): by a cfg this reading does not follow.
    let mut gate: Option<Option<BTreeSet<String>>> = None;
    for l in root_text.lines().map(str::trim) {
        if let Some(c) = l.strip_prefix("#[cfg(").and_then(|r| r.strip_suffix(")]")) {
            let inner = c.strip_prefix("any(").and_then(|r| r.strip_suffix(')')).unwrap_or(c);
            let set: Option<BTreeSet<String>> = inner
                .split(',')
                .map(|p| p.trim().strip_prefix("feature").and_then(|r| r.trim_start().strip_prefix('=')).and_then(|r| r.trim().strip_prefix('\u{22}')?.strip_suffix('\u{22}')).map(String::from))
                .collect();
            gate = Some(if gate.is_none() { set } else { None });
            continue;
        }
        if l.starts_with("#[cfg") {
            gate = Some(None);
            continue;
        }
        if l.starts_with("#[") || l.starts_with("//") || l.is_empty() {
            continue;
        }
        if let Some(Some(fs)) = gate.take()
            && let Some(m) = l.strip_prefix("pub ").unwrap_or(l).strip_prefix("mod ") {
                out.push((fs, m.trim_end_matches([';', '{', ' ']).to_string()));
            }
    }
    out
}

/// XTASK-AFFECTED-LOADER: per crate, the workspace crates its test build compiles code of (dev-dependencies
/// included), transitively. The crate's own edges always count. A dependency's edge onward (`B` -> `C`) counts
/// only when a module of `B` that names `C` is compiled in with the features `B` gets in that build (the union of
/// every edge into `B` there, plus [`RUN_FEATURES`]): niji-math's tests take boundary with `selftest`, and the
/// boundary modules that use niji-ld (`bootstrap`, `ld`, `arch`) are built only for the libc and ld.so
/// products, so a loader change does not reach niji-math's suites (DL-INIT-ORDER-2 ran them for 2203 s). Kept
/// whenever this cannot tell: features unknown (a `workspace = true` entry with its own features, a crate whose
/// features another crate's feature table sets), no module of `B` names `C` (a use this reading does not see).
fn build_closures(root: &Path, crates: &[Crate], nodes: &[Node]) -> BTreeMap<String, BTreeSet<String>> {
    type Edges = BTreeMap<String, Option<BTreeSet<String>>>;
    let names: BTreeSet<&str> = crates.iter().map(|c| c.name.as_str()).collect();
    let top = read(&root.join("Cargo.toml"));
    let ws = dep_edges(&top, "workspace.dependencies", None);
    let manifest: BTreeMap<&str, String> = crates.iter().map(|c| (c.name.as_str(), read(&root.join(&c.dir).join("Cargo.toml")))).collect();
    let edges = |c: &str, kind: &str| -> Edges { dep_edges(&manifest[c], kind, Some(&ws)).into_iter().filter(|(d, _)| d != c && names.contains(d.as_str())).collect() };
    let normal: BTreeMap<&str, Edges> = names.iter().map(|&c| (c, edges(c, "dependencies"))).collect();
    let dev: BTreeMap<&str, Edges> = names.iter().map(|&c| (c, edges(c, "dependencies").into_iter().chain(edges(c, "dev-dependencies")).collect())).collect();
    // `niji/selftest` in boundary's feature table: niji's features are set from outside, not followed.
    let mut cross: BTreeSet<String> = BTreeSet::new();
    for m in manifest.values() {
        let mut in_features = false;
        for l in m.lines().map(str::trim) {
            if l.starts_with('[') {
                in_features = l == "[features]";
            } else if in_features {
                cross.extend(l.split('\u{22}').skip(1).step_by(2).filter_map(|v| v.split_once('/')).map(|(d, _)| d.trim_end_matches('?').to_string()));
            }
        }
    }
    let gates: BTreeMap<&str, Vec<(BTreeSet<String>, String)>> = nodes.iter().filter(|n| n.root).map(|n| (n.krate.as_str(), module_gates(&n.text))).collect();
    let mut out = BTreeMap::new();
    for a in crates {
        let a_name = a.name.as_str();
        // The features each crate of the build gets: every edge into it, unified (None: unknown).
        let mut feats: Edges = BTreeMap::new();
        let mut members: BTreeSet<String> = BTreeSet::new();
        let mut stack: Vec<(String, Option<BTreeSet<String>>)> = dev[a_name].clone().into_iter().collect();
        while let Some((b, f)) = stack.pop() {
            if b == a.name {
                continue;
            }
            let slot = feats.entry(b.clone()).or_insert_with(|| Some(BTreeSet::new()));
            match (slot.as_mut(), f) {
                (Some(s), Some(f)) => s.extend(f),
                _ => *slot = None,
            }
            if members.insert(b.clone()) {
                stack.extend(normal[b.as_str()].clone());
            }
        }
        for (c, fs) in RUN_FEATURES {
            if let Some(Some(s)) = feats.get_mut(*c) {
                s.extend(fs.iter().map(|f| f.to_string()));
            }
        }
        let live = |b: &str, c: &str| -> bool {
            let Some(Some(f)) = feats.get(b).filter(|_| !cross.contains(b)) else { return true };
            let on = features_on(&manifest[b], f);
            let off = |m: &str| gates.get(b).is_some_and(|g| g.iter().any(|(fs, x)| x == m && fs.is_disjoint(&on)));
            let namers: Vec<&Node> = nodes.iter().filter(|n| n.krate == b && n.refs.iter().any(|(k, _)| k.as_deref() == Some(c))).collect();
            namers.is_empty() || namers.iter().any(|n| n.root || !off(&n.name))
        };
        // The crate's own edges (normal, dev and build: `parse_manifest`) always count.
        let mut seen: BTreeSet<String> = BTreeSet::new();
        let mut stack: Vec<String> = a.deps.iter().filter(|d| names.contains(d.as_str()) && **d != a.name).cloned().collect();
        while let Some(b) = stack.pop() {
            if seen.insert(b.clone()) {
                stack.extend(normal[b.as_str()].keys().filter(|c| live(&b, c)).cloned());
            }
        }
        out.insert(a.name.clone(), seen);
    }
    out
}

/// SO-MUTANT-PRODUCTS: the product groups (`so::GROUPS`) a test's text names beyond libc, which every set holds:
/// the interpreter (`INTERP`, `ld-linux`, `ld.so`), libm (`libm`, `-lm`), the placeholder libraries and libresolv,
/// the tools. `None` when the text names the whole products directory to a program that may read any of them
/// (`conformance`).
pub fn products_named(text: &str) -> Option<crate::so::Products> {
    use crate::so::Group;
    if text.contains("conformance") {
        return None;
    }
    let any = |words: &[&str]| words.iter().any(|w| text.contains(w));
    let mut set = std::collections::BTreeSet::from([Group::Libc]);
    for (g, words) in [
        (Group::Ld, &["INTERP", "ld-linux", "ld.so", "ld_so", "ldso"][..]),
        (Group::Libm, &["libm", "-lm", "libmvec"][..]),
        (Group::Libs, &["libpthread", "libdl", "librt", "libutil", "libanl", "malloc_debug", "libresolv", "-lpthread", "-ldl", "-lrt", "-lutil", "-lanl", "-lresolv", "placeholder"][..]),
        (Group::Tools, &["ldconfig", "localedef", "getconf", "getent", "iconv", "ldd"][..]),
    ] {
        if any(words) {
            set.insert(g);
        }
    }
    Some(crate::so::Products(set))
}

/// Whether a test target's text (its source and the support files it names) uses the products, so they are built
/// before it runs. `join("niji")`: the products directory under the target dir, as the ld tests that run the built
/// `ld.so` name it (`target().join("niji").join(Native::INTERP)`).
pub fn names_products(text: &str) -> bool {
    text.contains("target/niji")
        || text.contains("join(\"niji\")")
        || text.contains("libc.a")
        || text.contains("niji-crt1")
        || text.contains("conformance")
}

impl Repo {
    /// XTASK-AFFECTED-LAYOUT: can a change to `f` change what a static program links from `libc.a`? A source,
    /// data file or build script of a crate the libc product links (not a module compiled only for tests or only
    /// under a feature the product does not enable), a C or assembly source or header of csys (boundary's build
    /// script compiles it), the libc product crate itself (its hot-text list included) and the image tools.
    fn reaches_image(&self, f: &str) -> bool {
        if f.starts_with("csys/src/") || f.starts_with("csys/include/") || f.starts_with("crates/libc-so/") || IMAGE_TOOLS.contains(&f) {
            return true;
        }
        let Some(c) = self.crate_of(f).filter(|c| self.image.dirs.contains(&c.dir)) else { return false };
        let inner = &f[c.dir.len() + 1..];
        if inner == "build.rs" || inner == "Cargo.toml" {
            return true;
        }
        let Some(src) = inner.strip_prefix("src/") else { return false };
        let top = src.split('/').next().unwrap_or(src);
        let key = (c.name.clone(), top.split('.').next().unwrap_or(top).to_string());
        !self.test_only.contains(&key) && !self.image.off.contains(&key)
    }

    /// Is `krate::module` declared only under a test cfg?
    #[cfg(test)]
    pub fn test_only_has(&self, krate: &str, module: &str) -> bool {
        self.test_only.contains(&(krate.to_string(), module.to_string()))
    }

    /// XTASK-PLANTS-PRODUCTS-REBUILD: does test target `name` (of package `krate`, or of any package) use the products,
    /// by the rule `run` uses to build them? `None` when no target or more than one has that name.
    pub fn test_uses_products(&self, krate: Option<&str>, name: &str) -> Option<bool> {
        let mut found = self.targets.iter().filter(|t| t.name == name && krate.is_none_or(|k| t.krate == k));
        let first = found.next()?;
        if found.next().is_some() {
            return None;
        }
        Some(first.products)
    }

    /// PLANTS-REBUILD-ONLY-NEEDED: test target `name` (of package `krate`, or of any package, as
    /// [`Repo::test_uses_products`] finds it) as its package's directory (relative to the root) and the support
    /// directories of `tests/` it names; `None` when no target or more than one has that name.
    pub fn test_target_dirs(&self, krate: Option<&str>, name: &str) -> Option<(String, Vec<String>)> {
        let mut found = self.targets.iter().filter(|t| t.name == name && krate.is_none_or(|k| t.krate == k));
        let first = found.next()?;
        if found.next().is_some() {
            return None;
        }
        let dir = self.crates.iter().find(|c| c.name == first.krate)?.dir.clone();
        Some((dir, first.support.iter().cloned().collect()))
    }

    pub fn load(root: &Path) -> Repo {
        let top = read(&root.join("Cargo.toml"));
        let mut members = Vec::new();
        if let Some(i) = top.find("members")
            && let Some(open) = top[i..].find('[')
                && let Some(close) = top[i + open..].find(']') {
                    members = top[i + open + 1..i + open + close].split('\u{22}').skip(1).step_by(2).map(String::from).collect();
                }
        let mut crates = Vec::new();
        for dir in &members {
            let manifest = read(&root.join(dir).join("Cargo.toml"));
            let (name, deps) = parse_manifest(&manifest);
            if !name.is_empty() {
                let lib = root.join(dir).join("src/lib.rs").is_file() || manifest.lines().any(|l| l.trim() == "[lib]");
                crates.push(Crate { name, dir: dir.clone(), deps, lib });
            }
        }
        let aliases: BTreeMap<String, String> = crates.iter().map(|c| (c.name.replace('-', "_"), c.name.clone())).collect();
        let mut nodes = Vec::new();
        let mut targets = Vec::new();
        let mut support_texts = BTreeMap::new();
        let mut support_rust = BTreeSet::new();
        for c in crates.iter().filter(|c| c.dir != "xtask") {
            let cdir = root.join(&c.dir);
            // Nodes: top-level modules of src (one per file of boundary's `posix/`).
            let src = cdir.join("src");
            for p in sorted_dir(&src) {
                let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or_default().to_string();
                let mut files = Vec::new();
                if p.is_dir() {
                    files_under(&p, &["rs"], &mut files);
                } else if p.extension().is_some_and(|e| e == "rs") {
                    files.push(p.clone());
                } else {
                    continue;
                }
                if p.is_dir() && stem == "posix" && c.name == "niji-boundary" {
                    for f in files {
                        let n = f.file_stem().and_then(|s| s.to_str()).unwrap_or_default().to_string();
                        let text = read(&f);
                        nodes.push(Node { krate: c.name.clone(), section: sections_of(&n, "").into_iter().next(), hdr: sections_of(&n, &text), name: n, root: false, refs: refs_of(&text, &aliases), reexports: Vec::new(), text });
                    }
                    continue;
                }
                let text: String = files.iter().map(|f| read(f)).collect::<Vec<_>>().join("\n");
                let root_file = !p.is_dir() && (stem == "lib" || stem == "main");
                nodes.push(Node { krate: c.name.clone(), name: stem, root: root_file, section: None, hdr: sections_of("", &text), refs: refs_of(&text, &aliases), reexports: if root_file { reexports_of(&text) } else { Vec::new() }, text });
            }
            // Test targets: tests/*.rs and tests/*/main.rs, with the support directories they name.
            let tdir = cdir.join("tests");
            let entries = sorted_dir(&tdir);
            let subdirs: Vec<(String, PathBuf)> = entries.iter().filter(|p| p.is_dir()).map(|p| (p.file_name().and_then(|s| s.to_str()).unwrap_or_default().to_string(), p.clone())).collect();
            // AFFECTED-TESTS-ONE-LOAD, D-X.160: each support directory's files (path, text, references, closed), read once for
            // every target of the crate that names it (core's `oracle/` is named by about a hundred).
            type SupportFile = (String, String, BTreeSet<Ref>, bool);
            let mut support_files: BTreeMap<String, Vec<SupportFile>> = BTreeMap::new();
            if c.name == crate::products_area::PACKAGE {
                // PRODUCTS-AREA-BINARIES (D-X.218): each module of an area binary is a test set of its own (the logical
                // `(niji-products, <module>)`, `products_area::locate`), its text its own file; the support it includes
                // lives in other crates' `tests/` and is reached by path (the cross-crate rule of `select_files`).
                for p in entries.iter().filter(|p| p.is_dir() && p.join("main.rs").is_file()) {
                    for f in sorted_dir(p) {
                        let Some(name) = f.file_name().and_then(|s| s.to_str()).and_then(|n| n.strip_suffix(".rs")).filter(|n| *n != "main").map(str::to_string) else { continue };
                        let text = read(&f);
                        let products = names_products(&text);
                        targets.push(Target { krate: c.name.clone(), sections: sections_of(&name, &text), refs: refs_of(&text, &aliases), name, support: BTreeSet::new(), products, own: text.len(), text, uses: None });
                    }
                }
                continue;
            }
            for p in &entries {
                let (name, file) = if p.is_dir() {
                    if !p.join("main.rs").exists() {
                        continue;
                    }
                    (p.file_name().and_then(|s| s.to_str()).unwrap_or_default().to_string(), p.join("main.rs"))
                } else if p.extension().is_some_and(|e| e == "rs") {
                    (p.file_stem().and_then(|s| s.to_str()).unwrap_or_default().to_string(), p.clone())
                } else {
                    continue;
                };
                let mut text = read(&file);
                if p.is_dir() {
                    let mut all = Vec::new();
                    files_under(p, &["rs", "c", "h"], &mut all);
                    text = all.iter().map(|f| read(f)).collect::<Vec<_>>().join("\n");
                }
                let own = text.len();
                // The support directories the target names: as before, by the text read so far (its own, then the files
                // of each directory it names, in order).
                let mut support = BTreeSet::new();
                let mut named = text.clone();
                for (d, dp) in &subdirs {
                    if *dp != *p && named.contains(d.as_str()) {
                        support.insert(d.clone());
                        let files = support_files.entry(d.clone()).or_insert_with(|| {
                            let mut all = Vec::new();
                            files_under(dp, &["rs", "c", "h"], &mut all);
                            all.iter()
                                .map(|f| {
                                    let t = read(f);
                                    let (r, c) = refs_closed(&t, &aliases);
                                    (f.strip_prefix(root).unwrap_or(f).to_string_lossy().replace('\\', "/"), t, r, c)
                                })
                                .collect()
                        });
                        for (_, t, _, _) in files.iter() {
                            named.push('\n');
                            named.push_str(t);
                        }
                    }
                }
                // AFFECTED-SELECTION-FOLLOWUPS: the Rust files of those directories the target compiles, followed from its
                // own source through `#[path]`, `mod` and `include!` (`support_edges`); `None` when a line includes a file
                // by a path this reading cannot see.
                let rust: Vec<&str> = support.iter().flat_map(|d| support_files[d].iter()).map(|(rel, ..)| rel.as_str()).filter(|r| r.ends_with(".rs")).collect();
                let mut uses: Option<BTreeSet<String>> = None;
                if !rust.is_empty() {
                    let mut seen: BTreeSet<&str> = BTreeSet::new();
                    let mut stack = support_edges(&text, &rust);
                    while let Some(next) = stack.as_mut().and_then(Vec::pop) {
                        if seen.insert(next) {
                            let edges = support_edges(&support_files.values().flatten().find(|(rel, ..)| rel == next).map_or(String::new(), |f| f.1.clone()), &rust);
                            match (stack.as_mut(), edges) {
                                (Some(s), Some(e)) => s.extend(e),
                                _ => stack = None,
                            }
                        }
                    }
                    if stack.is_some() {
                        uses = Some(seen.into_iter().map(String::from).collect());
                    }
                }
                // The target's references: its own text's, and each support file it uses (computed once) when every part
                // is closed (`refs_closed`: then the union is what reading the joined text gives); else the joined text's.
                // A file it uses: a non-Rust file of a directory it names (named by stem: `support_namers`), and a Rust one
                // that `uses` holds (every Rust file of the directories when `uses` is `None`).
                let (mut refs, mut closed) = refs_closed(&text, &aliases);
                for d in &support {
                    for (rel, t, r, c) in support_files[d].iter().filter(|(rel, ..)| !rel.ends_with(".rs") || uses.as_ref().is_none_or(|u| u.contains(rel))) {
                        text.push('\n');
                        text.push_str(t);
                        if !support_texts.contains_key(rel) {
                            support_texts.insert(rel.clone(), t.clone());
                        }
                        closed &= *c;
                        if closed {
                            refs.extend(r.iter().cloned());
                        }
                    }
                }
                if !closed {
                    refs = refs_of(&text, &aliases);
                }
                let products = names_products(&text);
                targets.push(Target { krate: c.name.clone(), sections: sections_of(&name, &text), refs, name, support, products, text, own, uses });
            }
            support_rust.extend(support_files.values().flatten().map(|(rel, ..)| rel).filter(|r| r.ends_with(".rs")).cloned());
        }
        // GATE-TIER-2: the C entry points and the modules each one's body names.
        let mut entries: BTreeMap<String, Vec<Entry>> = BTreeMap::new();
        for (x, n) in nodes.iter().enumerate() {
            for (name, refs) in entries_of(&n.text, &aliases) {
                entries.entry(name).or_default().push(Entry { node: x, refs });
            }
        }
        // A symbol csys defines and hands to a Rust entry (`printf` -> `niji_vfprintf4`): the codemap's
        // "first implementation call" column. A stale codemap only loses these extra names.
        for l in read(&root.join("docs/codemap/symbols.tsv")).lines().skip(1) {
            let f: Vec<&str> = l.split('\t').collect();
            if let (Some(sym), Some(imp)) = (f.first(), f.get(3))
                && !entries.contains_key(*sym) && entries.contains_key(*imp) {
                    let to: Vec<Entry> = entries[*imp].iter().map(|e| Entry { node: e.node, refs: e.refs.clone() }).collect();
                    entries.insert(sym.to_string(), to);
                }
        }
        // AFFECTED-TESTS-ONE-LOAD, D-X.160: the nodes each reference names, by (crate, module), so that a count below goes from a
        // text's references to the nodes they name instead of asking every text about every node.
        let mut node_index: BTreeMap<(&str, &str), Vec<usize>> = BTreeMap::new();
        for (x, n) in nodes.iter().enumerate() {
            node_index.entry((n.krate.as_str(), n.name.as_str())).or_default().push(x);
        }
        // The nodes `refs` (of a text in crate `krate`) names: `(Some(c), m)` names `m` of `c`, `(None, m)` names `m` of `krate`.
        let named = |refs: &BTreeSet<Ref>, krate: &str| -> BTreeSet<usize> {
            refs.iter().filter_map(|(c, m)| node_index.get(&(c.as_deref().unwrap_or(krate), m.as_str()))).flatten().copied().collect()
        };
        let mut named_by: BTreeMap<usize, usize> = BTreeMap::new();
        let all_entries: Vec<&Entry> = entries.values().flatten().collect();
        for e in &all_entries {
            for x in named(&e.refs, &nodes[e.node].krate) {
                *named_by.entry(x).or_default() += 1;
            }
        }
        let entry_hubs: BTreeSet<usize> = named_by.into_iter().filter(|&(_, k)| k * 6 >= all_entries.len()).map(|(x, _)| x).collect();
        let mut conf = Vec::new();
        for p in sorted_dir(&root.join("conformance/c")) {
            if p.extension().is_some_and(|e| e == "c") {
                let name = p.file_stem().and_then(|s| s.to_str()).unwrap_or_default().to_string();
                let text = read(&p);
                let includes = text.lines().filter_map(|l| l.trim().strip_prefix("#include")).filter_map(|r| r.trim().strip_prefix('\u{22}')).filter_map(|r| r.split('\u{22}').next()).map(String::from).collect();
                let calls = c_words(&text).into_iter().filter(|w| entries.contains_key(*w)).map(String::from).collect();
                conf.push(Conf { sections: sections_of(&name, &text), name, includes, calls });
            }
        }
        // The C layer: the symbols of each source and where the repository names them.
        let mut csys = BTreeMap::new();
        let mut all_csys = Vec::new();
        files_under(&root.join("csys/src"), &["S", "c"], &mut all_csys);
        let rel = |p: &Path| p.strip_prefix(root).unwrap_or(p).to_string_lossy().replace('\\', "/");
        for p in &all_csys {
            let (r, text) = (rel(p), read(p));
            csys.insert(r.clone(), CsysFile { generated: text.contains("@generated"), symbols: csys_symbols(&r, &text), labels: csys_labels(&text) });
        }
        // AFFECTED-TESTS-ONE-LOAD, D-X.160: a hash set, since `sym_refs` asks it about every word of the scanned files.
        let symbols = SymSet::new(csys.values().filter_map(|c| c.symbols.as_ref()).flatten().map(String::as_str).collect());
        let mut csys_refs = BTreeMap::new();
        let mut scan = Vec::new();
        for (dir, exts) in [
            ("crates", &["rs", "c", "h", "S", "map", "ld", "lds", "version", "tsv", "txt", "toml", "sh", "py"][..]),
            ("conformance", &["c", "h", "sh"][..]),
            ("csys", &["c", "h", "S", "tsv"][..]),
            ("include", &["h"][..]),
            ("spec", &["tsv"][..]),
            ("scripts", &["sh", "py", "txt", "map"][..]),
            ("xtask/src", &["rs"][..]),
            ("layout", &["tsv"][..]),
        ] {
            files_under(&root.join(dir), exts, &mut scan);
        }
        // This command's own source names symbols in its unit tests.
        scan.retain(|p| !p.ends_with("xtask/src/affected.rs"));
        for p in &scan {
            sym_refs(&rel(p), &read(p), &symbols, &mut csys_refs);
        }
        // A hub: a node named by at least a sixth of all nodes (`x` names `y`: `(Some(y's crate), y)` or, in `y`'s crate,
        // `(None, y)` is one of `x`'s references).
        let mut names_of: Vec<usize> = vec![0; nodes.len()];
        for x in &nodes {
            for y in named(&x.refs, &x.krate) {
                names_of[y] += 1;
            }
        }
        let hubs = (0..nodes.len()).filter(|&y| names_of[y] * 6 >= nodes.len()).collect();
        let test_only = test_only_modules(&nodes);
        let image = image_of(root, &crates, &nodes);
        let closure = build_closures(root, &crates, &nodes);
        let mut xs = Vec::new();
        files_under(&root.join("xtask/src"), &["rs"], &mut xs);
        // XTASK-AFFECTED-TOOL-TESTS: the integration tests too, so a docs or tool path one of them names (the probe
        // client, `tools/probe/probe`) selects the xtask tests (`docs_readers`).
        files_under(&root.join("xtask/tests"), &["rs"], &mut xs);
        let xtask_texts = xs
            .iter()
            .map(|p| {
                let text = read(p);
                let text = if p.ends_with("xtask/src/affected.rs") { text.split("\n#[cfg(test)]\nmod tests {").next().unwrap_or_default().to_string() } else { text };
                (rel(p), text)
            })
            .collect();
        let mut examples = Vec::new();
        for c in &crates {
            let mut xs = Vec::new();
            files_under(&root.join(&c.dir).join("examples"), &["rs"], &mut xs);
            let top = format!("{}/examples/", c.dir);
            examples.extend(xs.iter().map(|p| (rel(p), p)).filter(|(r, _)| r.strip_prefix(&top).is_some_and(|n| !n.contains('/'))).map(|(r, p)| (r, read(p))));
        }
        examples.sort();
        let abi_sections = read(&root.join("spec/symbols.tsv")).lines().skip(1).filter_map(|l| { let mut c = l.split('\t'); Some((c.next()?.to_string(), c.next()?.parse().ok()?)) }).collect();
        Repo { crates, support_texts, support_rust, closure, nodes, targets, conf, hubs, test_only, image,csys, entries, entry_hubs, csys_refs, abi_sections, hdr_diff: fs::read_to_string(root.join(".changed.hdr")).ok(), fits: fit_files(root), xtask_texts, examples, xtask_diff: fs::read_to_string(root.join(".changed.xtask")).ok(), entry_diff: fs::read_to_string(root.join(".changed.abi")).ok(), entry_texts: ENTRY_TABLES.iter().filter_map(|f| fs::read_to_string(root.join(f)).ok().map(|t| (f.to_string(), t))).collect() }
    }

    /// The module of the graph a source path belongs to, `(crate, module)`, as `classify_path` names it.
    pub(crate) fn module_of(&self, path: &str) -> Option<(String, String)> {
        let c = self.crate_of(path)?;
        let inner = path[c.dir.len() + 1..].strip_prefix("src/")?;
        let parts: Vec<&str> = inner.split('/').collect();
        let stem = |s: &str| s.split('.').next().unwrap_or(s).to_string();
        let name = if c.name == "niji-boundary" && parts.len() >= 2 && parts[0] == "posix" { stem(parts[1]) } else { stem(parts[0]) };
        Some((c.name.clone(), name))
    }

    /// AFFECTED-LAYOUT-ROWS: the changed entries of entry table `f` when its base diff changes only entries
    /// ([`entry_change`]); `None` for any other file, without a diff or text, or for any other change.
    fn entry_change(&self, f: &str) -> Option<BTreeSet<String>> {
        if !ENTRY_TABLES.contains(&f) {
            return None;
        }
        entry_change(self.entry_diff.as_deref()?, f, self.entry_texts.get(f)?)
    }

    fn crate_of(&self, path: &str) -> Option<&Crate> {
        self.crates.iter().find(|c| path.starts_with(&format!("{}/", c.dir)))
    }

    /// `c` and every crate that depends on it.
    fn dependents(&self, c: &str) -> BTreeSet<String> {
        self.crates.iter().filter(|x| x.name == c || self.closure.get(&x.name).is_some_and(|d| d.contains(c))).map(|x| x.name.clone()).collect()
    }

    fn may_use(&self, user: &str, used: &str) -> bool {
        user == used || self.closure.get(user).is_some_and(|d| d.contains(used))
    }
}

// ---------------------------------------------------------------------------------------------
// The selection

#[derive(Default, Debug)]
pub struct Selection {
    pub full: Vec<String>,
    /// GATE-DEV-NO-FULL: the escalations a per-fix tier (`direct`, `wide`) leaves to the CI train's FULL gate, each
    /// `<file>: <reason>`; the file's bounded set ([`TrainClass`]) is selected in their place. `full` stays empty.
    pub train: Vec<String>,
    pub clippy: BTreeMap<String, String>,
    pub libs: BTreeMap<String, String>,
    /// (crate, target) -> reason
    pub tests: BTreeMap<(String, String), String>,
    pub conf: BTreeMap<String, String>,
    pub xtask_tests: bool,
    /// XTASK-RECORD-READERS: a record-only change's xtask tests ([`record_readers`]), and XTASK-DOC-READERS
    /// (D-X.219) those of a doc or data file only xtask code reads ([`file_readers`]), run in place of the whole
    /// suite while no other rule sets `xtask_tests` ([`Selection::xtask_narrowed`]).
    pub xtask_readers: XtaskReaders,
    /// XTASK-DOC-READERS: the records/ scan has been merged into `xtask_readers` (it runs once per selection).
    pub records_scanned: bool,
    /// xtask commands to run (`cargo xtask <c>`), for a changed audit/report module.
    pub xtask_cmds: BTreeSet<String>,
    /// `--only`: the named binaries and nothing else (no checks, no clippy): NOT a gate.
    pub only: bool,
    /// TOOLS-7 (3b): the ffi.rs <-> niji_csys.h agreement check (K5) runs: ffi.rs, `csys/include/` or
    /// `csys/src/machine/` changed. Cheap, and the check is otherwise part of the FULL `xtask test` only.
    pub k5: bool,
    pub notes: Vec<String>,
    /// The modules a narrowed change reaches, `(crate, module)` (the reverse closure; `bench-rows` maps them to
    /// the exported symbols and the bench rows that call them).
    pub modules: BTreeSet<(String, String)>,
    /// The crates selected WIDE (every dependent): `bench-rows` cannot narrow them.
    pub wide_crates: BTreeSet<String>,
    /// Product view (`bench-rows`): the closure does not pass through test-only modules (`Repo::test_only`).
    pub products: bool,
    /// GATE-TIER: the DIRECT tier (`Tier::Direct`, see `narrow_direct`); false = the wide rules.
    pub direct: bool,
    /// GATE-VALIDATION-SH-TESTS: `validation/` self-tests to run (`bash <path>` from the root) -> reason.
    pub scripts: BTreeMap<String, String>,
    /// XTASK-AFFECTED-EXAMPLES: an xtask command of an example step is selected (`example_steps`); those steps
    /// link and run the examples against the built products, so `cargo xtask so` runs first.
    pub example_steps: bool,
    /// HEADERS-ABI-REGEN: the generator checks a changed table selects ([`GEN_PRECHECKS`]), run before everything
    /// else in every tier; a red one stops the run.
    pub gen_prechecks: BTreeSet<String>,
    /// AFFECTED-COVERAGE: the test sets of `coverage::RUNS` a changed file covers (`coverage::Run::id`) -> reason.
    pub test_sets: BTreeMap<String, String>,
}

/// HEADERS-ABI-REGEN: a table that feeds more than one generator, and the checks that prove all of their outputs
/// agree with it. `spec/abi/layouts.tsv` feeds headers-gen and abi-gen, and `cargo xtask stubs` checks the Appendix C
/// layout test names abi-gen writes; a row written out by one generator alone showed only in the landing gate, after
/// hand-back (four header slices on 11-17). The checks take seconds, so a direct-tier gate shows it before hand-back,
/// and an escalated (FULL) one fails in seconds instead of after the whole suite.
///
/// HANDBACK-INLOOP-CHECKS widened it to every generator's inputs AND outputs (a hand edit of a generated file fails its
/// `--check` as surely as a table edit nobody regenerated): an entry ending in `/` is a directory prefix, any other a
/// file. The checks are [`crate::precheck::CHEAP_STEPS`] names (the FULL tier's seconds-long steps). Stub outputs
/// (`crates/*/tests/s<NN>_*_clauses.rs`, `_symbols.rs`) have no fixed path: [`gen_prechecks_for`] adds `stubs` for them.
pub const GEN_PRECHECKS: &[(&str, &[&str])] = &[
    // spec/abi/: layouts.tsv feeds abi-gen, headers-gen and stubs (initializers.tsv too); prototypes and versions feed
    // headers-gen, compat-gen and math-gen; langinfo.tsv locale-gen; native.tsv native-gen; compat-plan.tsv compat-gen.
    ("spec/abi/", &["abi-gen-check", "headers-gen-check", "compat-gen-check", "math-gen-check", "locale-gen-check", "native-gen-check", "stubs"]),
    ("headers/", &["headers-gen-check"]),
    ("libc-include/", &["headers-gen-check"]),
    ("crates/abi/src/layout.rs", &["abi-gen-check", "headers-gen-check"]),
    ("crates/abi/src/layout_aarch64.rs", &["abi-gen-check", "headers-gen-check"]),
    ("crates/abi/tests/appendix_c_layouts.rs", &["abi-gen-check", "headers-gen-check", "stubs"]),
    ("crates/abi/tests/appendix_c_layouts_aarch64.rs", &["abi-gen-check", "headers-gen-check"]),
    ("spec/unicode/", &["unicode-gen-check"]),
    ("crates/core/src/unicode/tables.rs", &["unicode-gen-check"]),
    ("crates/core/src/unicode/class_words.rs", &["unicode-gen-check"]),
    ("crates/core/src/names/dns/idna_tables.rs", &["unicode-gen-check"]),
    ("spec/encoding/", &["encodings-gen-check"]),
    ("crates/core/src/iconv/jis_tables.rs", &["encodings-gen-check"]),
    ("crates/core/src/iconv/cjk_tables.rs", &["encodings-gen-check"]),
    ("csys/syscalls.tsv", &["csys-gen-check"]),
    ("csys/src/sys/", &["csys-gen-check"]),
    ("csys/include/niji_sys.h", &["csys-gen-check"]),
    ("csys/include/niji_sysnr.h", &["csys-gen-check"]),
    ("csys/include/aarch64/niji_sysnr.h", &["csys-gen-check"]),
    ("crates/boundary/src/ffi_sys.rs", &["csys-gen-check"]),
    ("crates/boundary/src/ffi_sys_aarch64.rs", &["csys-gen-check"]),
    ("crates/boundary/src/nr.rs", &["csys-gen-check"]),
    ("crates/boundary/src/nr_aarch64.rs", &["csys-gen-check"]),
    ("crates/boundary/src/posix/s10_math.tsv", &["math-gen-check"]),
    ("crates/boundary/src/posix/s10_math_gen.rs", &["math-gen-check"]),
    ("csys/src/adapter/math_both.c", &["math-gen-check"]),
    ("csys/src/adapter/math_libc.c", &["math-gen-check"]),
    ("csys/src/adapter/math_libm.c", &["math-gen-check"]),
    ("crates/core/src/locale/builtin_items.rs", &["locale-gen-check"]),
    ("crates/boundary/src/native/", &["native-gen-check"]),
    ("crates/native/src/ffi.rs", &["native-gen-check"]),
    ("csys/src/machine/compat_aliases.S", &["compat-gen-check"]),
    ("crates/libm-so/compat_aliases.S", &["compat-gen-check"]),
    ("glibc-functional-spec.md", &["stubs"]),
    ("spec/clauses.tsv", &["stubs"]),
    ("spec/symbols.tsv", &["stubs"]),
    ("spec/primitives.tsv", &["stubs"]),
    ("crates/boundary/tests/appendix_a_primitives.rs", &["stubs"]),
];

/// The [`GEN_PRECHECKS`] checks one changed file selects (a directory entry matches every path under it).
pub fn gen_prechecks_for(f: &str) -> Vec<&'static str> {
    let mut out: Vec<&'static str> = Vec::new();
    for (p, checks) in GEN_PRECHECKS {
        if f == *p || (p.ends_with('/') && f.starts_with(p)) {
            out.extend(checks.iter().copied());
        }
    }
    // A stub file `cargo xtask stubs` writes: crates/<krate>/tests/s<NN>_<slug>_clauses.rs or _symbols.rs.
    let stub = f.strip_prefix("crates/").and_then(|r| r.split_once("/tests/")).map(|(_, t)| t).is_some_and(|t| {
        !t.contains('/') && t.starts_with('s') && t[1..].chars().take(2).all(|c| c.is_ascii_digit()) && (t.ends_with("_clauses.rs") || t.ends_with("_symbols.rs"))
    });
    if stub {
        out.push("stubs");
    }
    out
}

/// The prechecks `sel` runs first, in [`crate::precheck::CHEAP_STEPS`] order (`stubs` first): the ones its files
/// selected, and EVERY cheap step when the selection escalated to FULL, whatever the reason (HANDBACK-INLOOP-CHECKS:
/// a FULL-tier `stubs` red used to show after the whole suite, often after the hand-back; now it ends the run in
/// seconds). The FULL run that follows does not repeat them ([`full_steps`]); `cargo xtask test` run on its own still
/// runs them all. `--only` runs no prechecks.
pub fn prechecks(sel: &Selection) -> Vec<&'static str> {
    if sel.only {
        return Vec::new();
    }
    let every = !sel.full.is_empty() || !sel.train.is_empty();
    crate::precheck::CHEAP_STEPS.iter().copied().filter(|c| every || sel.gen_prechecks.contains(*c)).collect()
}

/// The escalated FULL run's steps after the prechecks (TOOLING-PAPERCUTS, audit item 9: the cheap steps ran twice):
/// whether `cargo xtask stubs` still runs (no: the `stubs` precheck is the same function), and `cargo xtask test`'s
/// command, with [`crate::precheck::CHEAP_DONE`] when the prechecks were every cheap step. A precheck red ends the
/// run before this (`run_prechecks_or_stop`), so reaching here means they were green.
pub fn full_steps(sel: &Selection) -> (bool, Vec<&'static str>) {
    let pre = prechecks(sel);
    let all = pre == crate::precheck::CHEAP_STEPS;
    let mut test = vec!["cargo", "xtask", "test"];
    if all {
        test.push(crate::precheck::CHEAP_DONE);
    }
    (!pre.contains(&"stubs"), test)
}

/// The first step of a run: `sel`'s prechecks; any red one ends the run (`Err`) before anything else starts, with the
/// fix of each.
fn run_prechecks_or_stop(root: &Path, log: &Path, sel: &Selection) -> Result<(), String> {
    if prechecks(sel).is_empty() {
        return Ok(());
    }
    println!("prechecks (generator checks of the changed files; every cheap FULL step when escalated):");
    let red = run_gen_prechecks(root, log, sel);
    if red.is_empty() {
        return Ok(());
    }
    print!("{}", summary(&read(log)));
    println!("affected: FAILED (a precheck; nothing else was run)");
    for c in &red {
        println!("  {c}: {}", crate::precheck::fix(c));
    }
    Err(format!("a generator precheck failed: {}", red.join(", ")))
}

/// Every precheck of `sel` (`prechecks`), each logged on its own; the names of the red ones.
fn run_gen_prechecks(root: &Path, log: &Path, sel: &Selection) -> Vec<&'static str> {
    let mut red = Vec::new();
    for c in prechecks(sel) {
        if check_logged(log, &format!("precheck {c}"), crate::cheap_step(root, c)).is_err() {
            red.push(c);
        }
    }
    red
}

/// GATE-TIER (coordinator ruling 10-11, owner intent "only run the tests that are impacted by a fix for gate runs and
/// then run the whole test suite for the RC merge"): how far a per-change selection reaches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tier {
    /// The default of `xtask affected` (per-fix gates): the changed modules and their one-hop users only.
    Direct,
    /// The earlier rules: the reverse closure, every section it spans, targets without a section.
    Wide,
    /// Everything (`cargo xtask test`): what a landing gate runs.
    Full,
}

impl Tier {
    fn parse(s: &str) -> Result<Tier, String> {
        match s {
            "direct" => Ok(Tier::Direct),
            "wide" => Ok(Tier::Wide),
            "full" => Ok(Tier::Full),
            _ => Err(format!("--tier: `{s}` is not direct, wide or full")),
        }
    }
}

fn add<K: Ord>(m: &mut BTreeMap<K, String>, k: K, why: &str) {
    m.entry(k).or_insert_with(|| why.to_string());
}

impl Selection {
    fn wide(&mut self, repo: &Repo, krate: &str, why: &str) {
        let deps = repo.dependents(krate);
        self.wide_crates.insert(krate.to_string());
        add(&mut self.clippy, krate.to_string(), why);
        for d in &deps {
            add(&mut self.libs, d.clone(), why);
        }
        for t in repo.targets.iter().filter(|t| deps.contains(&t.krate)) {
            add(&mut self.tests, (t.krate.clone(), t.name.clone()), why);
        }
        for c in &repo.conf {
            add(&mut self.conf, c.name.clone(), why);
        }
    }

    /// AFF-OWNER (TOOL-CLEAN, 2026-10-08): the unit tests of the crate that OWNS a changed source file always run,
    /// whatever the module graph reached. `narrow` can hand a re-exported module to `wide` of ANOTHER crate (the
    /// one whose module was reached), whose dependents do not include the owner (a dependency of it), and a
    /// `--files` run of a core file then ran conformance programs and no cargo suite, which read as a pass.
    fn own_suite(&mut self, repo: &Repo, f: &str) {
        let Some(c) = repo.crate_of(f) else { return };
        if f[c.dir.len() + 1..].starts_with("src/") && f.ends_with(".rs") {
            add(&mut self.libs, c.name.clone(), &format!("{f}: the unit tests of the crate that owns the file"));
        }
    }

    /// XTASK-AFFECTED-LAYOUT: the start-up layout tests ([`LAYOUT_TESTS`]) for a change that reaches `libc.a`.
    fn layout_tests(&mut self, repo: &Repo, f: &str) {
        let why = format!("{f}: linked into libc.a, whose whole static image the start-up layout tests measure");
        for (k, t) in LAYOUT_TESTS {
            if repo.targets.iter().any(|x| x.krate == *k && x.name == *t) {
                add(&mut self.tests, (k.to_string(), t.to_string()), &why);
            }
        }
        let why = format!("{f}: linked into libc.a, any of whose code can make a system call a server's profile refuses");
        for (k, t) in IMAGE_WIDE_TESTS {
            if repo.targets.iter().any(|x| x.krate == *k && x.name == *t) {
                add(&mut self.tests, (k.to_string(), t.to_string()), &why);
            }
        }
    }

    fn all_conf(&mut self, repo: &Repo, why: &str) {
        for c in &repo.conf {
            add(&mut self.conf, c.name.clone(), why);
        }
    }

    /// XTASK-AFFECTED-MATH (ruling #3188): the tests that can observe the math exports, for a change of their wiring
    /// (`s10_math.tsv`, `s10_math_gen.rs`, the `math_*.c` forwarders) or of a generated coefficient file. The export
    /// module itself as if it had changed (rule 4 of the tier: its users, the targets naming it, the conformance
    /// programs calling its entries), every test target of `niji-math` (the libm product, clause and kernel suites),
    /// every target of any crate whose own source names `s10_math` or `libm` or carries section 10, the unit tests of
    /// both crates, and every conformance program that carries section 10 or calls an entry of the export modules.
    fn math_exports(&mut self, repo: &Repo, why: &str) {
        let via = |what: &str| format!("{why}: {what}");
        if self.direct {
            self.narrow_direct(repo, "niji-boundary", "s10_math_gen", MATH_GEN);
        } else {
            self.narrow(repo, "niji-boundary", "s10_math_gen", MATH_GEN);
        }
        for c in [MATH_EXPORTS_CRATE, MATH_CRATE] {
            add(&mut self.libs, c.to_string(), &via("the unit tests of the export and kernel crates"));
            add(&mut self.clippy, c.to_string(), &via("the export and kernel crates"));
        }
        for t in &repo.targets {
            let own = &t.text[..t.own.min(t.text.len())];
            if t.krate == MATH_CRATE {
                add(&mut self.tests, (t.krate.clone(), t.name.clone()), &via("a niji-math suite (they call the math exports)"));
            } else if own.contains("s10_math") || own.contains("libm") || t.sections.contains(&10) {
                add(&mut self.tests, (t.krate.clone(), t.name.clone()), &via("the test names s10_math or libm, or carries section 10"));
            }
        }
        let export_nodes: BTreeSet<usize> = repo.nodes.iter().enumerate().filter(|(_, n)| n.krate == MATH_EXPORTS_CRATE && (n.name == "s10_math_gen" || n.name == "s10_math")).map(|(i, _)| i).collect();
        for c in &repo.conf {
            if c.sections.contains(&10) {
                add(&mut self.conf, c.name.clone(), &via("the program carries section 10"));
            } else if let Some(sym) = c.calls.iter().find(|s| repo.entries[*s].iter().any(|e| export_nodes.contains(&e.node))) {
                add(&mut self.conf, c.name.clone(), &via(&format!("the program calls the math export `{sym}`")));
            }
        }
    }

    /// XTASK-AFFECTED-MATH: what a generated coefficient file selects (also for its fit and the tables generator,
    /// XTASK-AFFECTED-MATH-2). The family's users: the `coeffs` module as if it had changed (its one-hop users in the
    /// tier), the math export tests and `cargo xtask tables --check`.
    fn math_coeffs(&mut self, repo: &Repo, f: &str) {
        if self.direct {
            self.narrow_direct(repo, MATH_CRATE, "coeffs", f);
        } else {
            self.narrow(repo, MATH_CRATE, "coeffs", f);
        }
        self.math_exports(repo, &format!("{f}: generated coefficients"));
        self.xtask_cmds.insert("tables --check".to_string());
        // XTASK-AFFECTED-LAYOUT: the coefficients are linked into libc.a; a fit or the generator selects what they do.
        self.layout_tests(repo, f);
    }

    /// A change in module `name` of crate `krate`.
    fn narrow(&mut self, repo: &Repo, krate: &str, name: &str, file: &str) {
        let Some(start) = repo.nodes.iter().position(|n| n.krate == krate && n.name == name) else {
            return self.wide(repo, krate, &format!("{file}: module `{name}` not found in the module graph"));
        };
        // Reverse closure over references.
        let mut affected: BTreeSet<usize> = BTreeSet::from([start]);
        let mut parent: BTreeMap<usize, usize> = BTreeMap::new();
        let mut frontier: BTreeSet<usize> = BTreeSet::new();
        let mut depth: BTreeMap<usize, u32> = BTreeMap::new();
        let mut stack = vec![start];
        while let Some(y) = stack.pop() {
            // A hub (`sys`, `conv`, `error`, ...: named by a sixth of all modules) is affected when
            // it names an affected module, but its users are not followed: at module granularity
            // everything reaches a hub and the hub reaches everything, which would select the
            // whole workspace for any change. A change IN a hub follows its users.
            if y != start && repo.hubs.contains(&y) {
                continue;
            }
            for (x, nx) in repo.nodes.iter().enumerate() {
                let ny = &repo.nodes[y];
                // The translation layer is entered from another crate at the modules that name the
                // changed one, and followed through one more helper module, then into the `posix/sNN` files only:
                // the helper modules name each other in a cycle, so following them all would reach
                // every section.
                if frontier.contains(&y) && nx.section.is_none() {
                    continue;
                }
                let names_it = nx.refs.contains(&(Some(ny.krate.clone()), ny.name.clone())) || (nx.krate == ny.krate && nx.refs.contains(&(None, ny.name.clone())));
                if self.products && repo.test_only.contains(&(nx.krate.clone(), nx.name.clone())) {
                    continue;
                }
                if !affected.contains(&x) && names_it && repo.may_use(&nx.krate, &ny.krate) {
                    affected.insert(x);
                    if nx.krate == "niji-boundary" && nx.section.is_none() {
                        // Depth in helper modules since the entry from another crate.
                        let d = if ny.krate != nx.krate { 1 } else { depth.get(&y).copied().unwrap_or(0) + 1 };
                        depth.insert(x, d);
                        if d >= 2 {
                            frontier.insert(x);
                        }
                    }
                    parent.insert(x, y);
                    stack.push(x);
                }
            }
        }
        self.modules.extend(affected.iter().map(|&i| (repo.nodes[i].krate.clone(), repo.nodes[i].name.clone())));
        let label = |i: usize| format!("{}::{}", repo.nodes[i].krate, repo.nodes[i].name);
        let chain: Vec<String> = affected.iter().filter(|&&i| i != start).map(|&i| format!("{} (via {})", label(i), label(parent[&i]))).collect();
        let hubs: Vec<String> = affected.iter().filter(|&&i| repo.hubs.contains(&i)).map(|&i| label(i)).collect();
        self.notes.push(format!("{file}: module {} reaches {} modules: {}; hubs reached but not followed: {}", label(start), chain.len(), chain.join(", "), if hubs.is_empty() { "none".to_string() } else { hubs.join(", ") }));
        let idents: BTreeSet<&str> = affected.iter().map(|&i| repo.nodes[i].name.as_str()).collect();
        // A re-exported module cannot be followed by name.
        for &i in &affected {
            let n = &repo.nodes[i];
            if n.root {
                continue;
            }
            for root in repo.nodes.iter().filter(|r| r.root && r.krate == n.krate) {
                if root.reexports.iter().any(|stmt| stmt.contains(&n.name) || (stmt.contains("*") && stmt.iter().any(|w| idents.contains(w.as_str())))) {
                    add(&mut self.clippy, krate.to_string(), &format!("{file} changed"));
                    return self.wide(repo, &n.krate, &format!("{file}: module `{}` of `{}` is re-exported at its crate root", n.name, n.krate));
                }
            }
        }
        let mut sections: BTreeSet<u32> = BTreeSet::from([0]);
        sections.extend(affected.iter().filter_map(|&i| repo.nodes[i].section));
        let secs: Vec<String> = sections.iter().map(u32::to_string).collect();
        let via = |t: &str| format!("{file}: {t}");
        add(&mut self.clippy, krate.to_string(), &format!("{file} changed"));
        let mut crates_in: BTreeSet<&str> = affected.iter().map(|&i| repo.nodes[i].krate.as_str()).collect();
        crates_in.insert(krate);
        for c in crates_in {
            add(&mut self.libs, c.to_string(), &via(&format!("unit tests of a crate with an affected module ({} affected modules)", affected.len())));
        }
        let eligible = repo.dependents(krate);
        for t in repo.targets.iter().filter(|t| eligible.contains(&t.krate)) {
            let why = if let Some((_, r)) = t.refs.iter().find(|(c, m)| affected.iter().any(|&i| repo.nodes[i].name == *m && c.as_ref().is_none_or(|c| *c == repo.nodes[i].krate))) {
                via(&format!("references affected module `{r}`"))
            } else if let Some(s) = t.sections.intersection(&sections).next() {
                via(&format!("spec section {s} (affected sections {})", secs.join(",")))
            } else if t.sections.is_empty() {
                via("carries no spec section (cannot be shown unrelated)")
            } else {
                continue;
            };
            add(&mut self.tests, (t.krate.clone(), t.name.clone()), &why);
        }
        for c in &repo.conf {
            let why = if let Some(s) = c.sections.intersection(&sections).next() {
                via(&format!("spec section {s} (affected sections {})", secs.join(",")))
            } else if c.sections.is_empty() {
                via("carries no spec section (cannot be shown unrelated)")
            } else {
                continue;
            };
            add(&mut self.conf, c.name.clone(), &why);
        }
    }

    /// GATE-TIER, the DIRECT tier: a change in module `name` of crate `krate` selects
    /// * the unit tests of the crates holding the module and its one-hop users (modules that name it; not
    ///   transitive, hubs and test-support modules included as users but see below),
    /// * the test targets that name the module or one of those users (a user that is a hub or a test-only module,
    ///   e.g. `selftest`, does not select its own namers: that would reach most of the workspace again),
    /// * the targets and conformance programs carrying a spec section of the module or of a one-hop `posix/sNN`
    ///   user (never section 0 by default, never "carries no section"),
    /// * the targets carrying the spec section of a C entry (a `posix/sNN` definition) whose body names the module or
    ///   a one-hop user that is not a hub, an entry hub or test support: the products tests reach a helper module this way.
    ///
    /// A module re-exported at its crate root cannot be followed by name: wide, as before. Escalations to FULL are
    /// decided before this (`classify`). Data (GATE-TIME, 100 gates): every real failure was in a target the change
    /// names directly; the reverse closure caught only flakes. The landing gate runs everything.
    fn narrow_direct(&mut self, repo: &Repo, krate: &str, name: &str, file: &str) {
        self.narrow_direct_by(repo, krate, name, file, None);
    }

    /// AFFECTED-LAYOUT-ROWS: the direct tier for a change to an entry table ([`ENTRY_TABLES`]) that changes only the
    /// `entries` ([`entry_change`]). As [`Selection::narrow_direct`], with the module's users narrowed to the modules
    /// whose text names a changed entry (as a whole word: through any import, alias of the module or glob), and the
    /// targets to those naming a changed entry or one of those users. A module that names the table's module but no
    /// changed entry cannot see the change: entries are plain `#[repr(C)]` types, and a type no code names changes no
    /// code. The table's own crate keeps its unit tests (and clippy).
    fn narrow_entries(&mut self, repo: &Repo, krate: &str, name: &str, file: &str, entries: &BTreeSet<String>) {
        self.narrow_direct_by(repo, krate, name, file, Some(entries));
    }

    fn narrow_direct_by(&mut self, repo: &Repo, krate: &str, name: &str, file: &str, only: Option<&BTreeSet<String>>) {
        let Some(start) = repo.nodes.iter().position(|n| n.krate == krate && n.name == name) else {
            return self.wide(repo, krate, &format!("{file}: module `{name}` not found in the module graph"));
        };
        let ns = &repo.nodes[start];
        // GATE-TIER-2: a module re-exported at its crate root (`pub use errno::{Errno, KResult};`) is used through the
        // re-exported names too: a module naming `niji_kernel::Errno` (or `crate::Errno` inside the crate) is a user.
        // Only a glob re-export (`pub use m::*;`) cannot be followed by name: wide, as before.
        let mut items: BTreeSet<String> = BTreeSet::new();
        if !ns.root {
            for root in repo.nodes.iter().filter(|r| r.root && r.krate == ns.krate) {
                for stmt in root.reexports.iter().filter(|stmt| stmt.contains(&ns.name)) {
                    if stmt.contains("*") {
                        add(&mut self.clippy, krate.to_string(), &format!("{file} changed"));
                        return self.wide(repo, krate, &format!("{file}: module `{name}` of `{krate}` is glob re-exported at its crate root"));
                    }
                    items.extend(stmt.iter().filter(|w| !matches!(w.as_str(), "pub" | "use" | "crate" | "self" | "super" | "as" | "in") && **w != ns.name).cloned());
                }
            }
        }
        if !items.is_empty() {
            self.notes.push(format!("{file}: module `{name}` is re-exported at its crate root as {}: their namers are users", items.iter().cloned().collect::<Vec<_>>().join(", ")));
        }
        let names_item = |nx: &Node| items.iter().any(|it| nx.refs.contains(&(Some(krate.to_string()), it.clone())) || (nx.krate == krate && nx.refs.contains(&(None, it.clone()))));
        let users: Vec<usize> = repo
            .nodes
            .iter()
            .enumerate()
            .filter(|&(x, nx)| {
                x != start
                    && repo.may_use(&nx.krate, krate)
                    && !(self.products && repo.test_only.contains(&(nx.krate.clone(), nx.name.clone())))
                    && match only {
                        Some(es) => es.iter().any(|e| names_word(&nx.text, e)),
                        None => nx.refs.contains(&(Some(krate.to_string()), name.to_string())) || (nx.krate == krate && nx.refs.contains(&(None, name.to_string()))) || names_item(nx),
                    }
            })
            .map(|(x, _)| x)
            .collect();
        let label = |i: usize| format!("{}::{}", repo.nodes[i].krate, repo.nodes[i].name);
        self.modules.insert((krate.to_string(), name.to_string()));
        self.modules.extend(users.iter().map(|&i| (repo.nodes[i].krate.clone(), repo.nodes[i].name.clone())));
        let whose = match only {
            Some(es) => {
                self.notes.push(format!("{file}: DIRECT tier, entries only ({} changed: {}): module {} and the {} modules naming them: {}", es.len(), es.iter().cloned().collect::<Vec<_>>().join(", "), label(start), users.len(), users.iter().map(|&i| label(i)).collect::<Vec<_>>().join(", ")));
                "sections of the modules naming the changed entries"
            }
            None => {
                self.notes.push(format!("{file}: DIRECT tier: module {} and its {} one-hop users: {}", label(start), users.len(), users.iter().map(|&i| label(i)).collect::<Vec<_>>().join(", ")));
                "sections of the module and its one-hop users"
            }
        };
        // Modules whose namers are selected: the changed one (not for an entries-only change: naming the table's
        // module is not naming a changed entry), and users that are neither hubs nor test support.
        let mut named: Vec<usize> = if only.is_some() { Vec::new() } else { vec![start] };
        named.extend(users.iter().copied().filter(|&i| !repo.hubs.contains(&i) && !repo.test_only.contains(&(repo.nodes[i].krate.clone(), repo.nodes[i].name.clone()))));
        let mut sections: BTreeSet<u32> = BTreeSet::new();
        sections.extend(ns.section);
        sections.extend(users.iter().filter_map(|&i| repo.nodes[i].section));
        let secs: Vec<String> = sections.iter().map(u32::to_string).collect();
        // XTASK-PLANTS-TRACKED-COPY: the sections of the C entries the change reaches. A test that diffs the products
        // (`catalogs_products`) reaches a module only through the entries its C program calls, so it names no module and
        // carries only sections; a module behind a helper (legacy::intl, used by boundary::catalog, which the
        // `posix/s07_locale` entries name) has no section of its own nor a `posix/sNN` one-hop user, and selected none of
        // them. An entry counts when its body names the module or a one-hop user that is neither a hub, an entry hub nor
        // test support (as for conformance programs, which have their own call-based rule below and do not use these).
        let entry_names = |e: &Entry, i: usize| e.refs.iter().any(|(m_c, m)| repo.nodes[i].name == *m && repo.nodes[i].krate == *m_c.as_deref().unwrap_or(repo.nodes[e.node].krate.as_str()));
        let mut entry_secs: BTreeMap<u32, String> = BTreeMap::new();
        for (sym, es) in &repo.entries {
            for e in es {
                let Some(s) = repo.nodes[e.node].section.filter(|s| !sections.contains(s) && !entry_secs.contains_key(s)) else {
                    continue;
                };
                if let Some(i) = named.iter().copied().find(|&i| !repo.entry_hubs.contains(&i) && entry_names(e, i)) {
                    entry_secs.insert(s, format!("`{sym}` in {} names {}", label(e.node), label(i)));
                }
            }
        }
        if !entry_secs.is_empty() {
            self.notes.push(format!("{file}: DIRECT tier: sections of the C entries reached: {}", entry_secs.iter().map(|(s, w)| format!("{s} ({w})")).collect::<Vec<_>>().join(", ")));
        }
        let via = |t: &str| format!("{file}: {t}");
        add(&mut self.clippy, krate.to_string(), &format!("{file} changed"));
        let mut crates_in: BTreeSet<&str> = users.iter().map(|&i| repo.nodes[i].krate.as_str()).collect();
        crates_in.insert(krate);
        for c in crates_in {
            add(&mut self.libs, c.to_string(), &via("unit tests of the crate of the module or of a one-hop user"));
        }
        let eligible = repo.dependents(krate);
        for t in repo.targets.iter().filter(|t| eligible.contains(&t.krate)) {
            let why = if let Some((_, r)) = t.refs.iter().find(|(c, m)| named.iter().any(|&i| repo.nodes[i].name == *m && c.as_ref().is_none_or(|c| *c == repo.nodes[i].krate)) || (c.as_deref() == Some(krate) && items.contains(m))) {
                via(&format!("names `{r}` (the module, a name it re-exports or a one-hop user)"))
            } else if let Some(e) = only.and_then(|es| es.iter().find(|e| names_word(&t.text, e))) {
                via(&format!("names the changed entry `{e}`"))
            } else if let Some(s) = t.sections.intersection(&sections).next() {
                via(&format!("spec section {s} ({whose}: {})", secs.join(",")))
            } else if let Some((s, w)) = entry_secs.iter().find(|(s, _)| t.sections.contains(s)) {
                via(&format!("spec section {s} of a C entry the change reaches ({w})"))
            } else {
                continue;
            };
            add(&mut self.tests, (t.krate.clone(), t.name.clone()), &why);
        }
        // GATE-TIER-3b: a test that compiles C support files it names (`oracle/aio_diff.c`) and diffs their printed
        // output runs the changed module when such a file calls an output entry (`ORACLE_OUTPUT`) defined in the module
        // or whose body names it (not an entry hub): a printf change broke aio_products. One-hop users are not followed
        // (they took the replay to 4507 targets); a core-only printf change reaches the oracle diffs only in FULL, as on next. GATE-TIER-3
        // narrowed an oracle file's change to the tests naming it, which had hidden this reach behind the directory rule.
        // Other entries such a file calls (`memcpy`, `fork`) are helpers, left to the wide tier as for conformance programs.
        let calls_in: BTreeSet<&str> = repo
            .entries
            .iter()
            .filter(|(sym, _)| ORACLE_OUTPUT.contains(&sym.as_str()))
            .filter(|(_, es)| es.iter().any(|e| e.node == start || (!repo.entry_hubs.contains(&start) && e.refs.iter().any(|(m_c, m)| *m == ns.name && m_c.as_deref().unwrap_or(repo.nodes[e.node].krate.as_str()) == krate))))
            .map(|(s, _)| s.as_str())
            .collect();
        if !calls_in.is_empty() {
            for t in repo.targets.iter().filter(|t| eligible.contains(&t.krate) && !t.support.is_empty()) {
                if let Some((p, sym)) = support_c_call(repo, t, &calls_in) {
                    add(&mut self.tests, (t.krate.clone(), t.name.clone()), &via(&format!("its support file {p} calls `{sym}`, whose entry is in the module or names it")));
                }
            }
        }
        // GATE-TIER-2: a conformance program calling a C entry point that is defined in the changed module or whose
        // body names the changed module or a one-hop user in another crate (a hub or test-support user excluded, as for
        // the targets; a module most entry bodies name is followed only when it changed). Same-crate users are left to
        // the spec sections: following them selected nearly every program for a stdio change. The entry's module must
        // also share a spec section with the program: a program of another section (or of none: native_v1, x_overrides)
        // that only uses the entry as a helper (`fclose` in s00_errno) is left to the wide and full tiers, as before.
        // GATE-TIER-3: a cross-crate user is followed for a program only when the user carries one of the program's
        // sections, or carries none while the changed module carries one: a sectionless core module (`pattern`) reached
        // sectionless boundary helpers (`process`, `locale`) whose entries (`_exit`, `freelocale`) pulled in s01/s07/s23.
        // Only the user's `posix/sNN` file section counts (a header naming §1 in passing, as `process` does, does not);
        // a user without one is followed when the changed module's own sections meet the program's.
        let follow = |i: usize, c: &Conf| match repo.nodes[i].section {
            Some(s) => c.sections.contains(&s),
            None => !ns.hdr.is_disjoint(&c.sections),
        };
        let reached = |e: &Entry, c: &Conf| e.node == start || e.refs.iter().any(|(m_c, m)| named.iter().any(|&i| (i == start || (repo.nodes[i].krate != krate && !repo.entry_hubs.contains(&i) && follow(i, c))) && repo.nodes[i].name == *m && repo.nodes[i].krate == *m_c.as_deref().unwrap_or(repo.nodes[e.node].krate.as_str())));
        for c in &repo.conf {
            if let Some(s) = c.sections.intersection(&sections).next() {
                add(&mut self.conf, c.name.clone(), &via(&format!("spec section {s} ({whose}: {})", secs.join(","))));
            } else if let Some(sym) = c.calls.iter().find(|s| repo.entries[*s].iter().any(|e| reached(e, c) && repo.nodes[e.node].section.is_some_and(|x| c.sections.contains(&x)))) {
                add(&mut self.conf, c.name.clone(), &via(&format!("calls `{sym}`, whose entry is in the module or names it or a one-hop user")));
            }
        }
    }
}

enum Class {
    Full(&'static str),
    /// XTASK-PRECHECK-SKIP-ASM-AFFECTED: `csys/start/*.S`, `csys/owner/owner.S` (`crt_map`).
    CrtObject,
    /// AFFECTED-COVERAGE: a data file code reads at build or test time ([`DATA_FILES`]).
    Data(&'static DataFile),
    Docs,
    Nothing(&'static str),
    AllConf,
    XtaskOwn,
    /// bench/ and benchmarks/: data the xtask unit tests read (limits, rows, sentinels), so `-p xtask` runs.
    XtaskData,
    XtaskAudit(&'static [&'static str]),
    /// XTASK-AFFECTED-XTASK-TESTS: xtask test code only (`xtask/tests/`, or a source whose diff stays inside its
    /// trailing `#[cfg(test)]` module): the xtask unit tests, clippy and `cargo xtask static`, not FULL.
    XtaskTestCode,
    /// XTASK-AFFECTED-XTASK: a module of [`XTASK_TOOLS`]: the xtask unit tests, clippy and `cargo xtask static`.
    XtaskTool,
    /// XTASK-AFFECTED-MATH: the math export wiring (`s10_math.tsv`, `s10_math_gen.rs`, `csys/src/adapter/math_*.c`).
    MathWiring,
    /// XTASK-AFFECTED-MATH: a generated coefficient file `crates/math/src/coeffs/<family>.rs`.
    MathCoeffs,
    /// XTASK-AFFECTED-MATH-2: a fit file `crates/math/fits/<name>.fit` (the input of `cargo xtask remez`).
    MathFit,
    /// XTASK-AFFECTED-MATH-2: the tables generator `crates/mathtools/src/tables.rs` (`cargo xtask tables`).
    MathTables,
    /// D-X.39: another `crates/mathtools/src/` source that a generator is built from (`mathtools_feeds`): its own
    /// mapping plus the check of each generated set it feeds.
    MathToolFeed(Feeds),
    /// GATE-VALIDATION-SH-TESTS: a `validation/` script with self-tests (`VALIDATION_COVERED`): those self-tests run.
    ValidationScript(&'static [&'static str]),
    /// XTASK-AFFECTED-RECORDS (D-X.57): a file under `records/` (a decision, compat or saturation record, a view's
    /// head or tail, `views.toml`). Its readers are all xtask: `records check`, `records-gen` (the views), `register`,
    /// `compat-ids`, `trace` and `layout`'s decision rule, every one a step of `cargo xtask static`, and their unit
    /// tests in `-p xtask`; plus any target or crate whose code names the path (`path_readers`).
    Records,
    /// XTASK-AFFECTED-RECORDS (D-X.57): the layout manifest `layout/contracts.tsv`: `cargo xtask layout-check` on fresh
    /// products, `layout`'s static rules (`cargo xtask static`) and the xtask unit tests that read it.
    LayoutManifest,
}

/// D-X.39: which generated sets a niji-mathtools source feeds. `remez`: the fitted coefficient files
/// (`cargo xtask remez --check <every fit>`); `tables`: the constant tables and `crates/math/KERNELS.md`
/// (`cargo xtask tables --check`, `kernel-index --check`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Feeds {
    pub remez: bool,
    pub tables: bool,
}

/// D-X.39: the generator inputs under `crates/mathtools/src/` (the fitting code reached CI without `remez --check`
/// before this map). The remez binary is built from `remez.rs` and `mp/`; the tables binary from `tables.rs`, the
/// `*_tables.rs` modules and `mp/`; `lib.rs` declares both. `cmp.rs`, `cplx.rs` and `bin/mathcmp.rs` feed no
/// generated file (the comparison tool): `None`, the ordinary mapping only. `tables.rs` keeps its own class.
fn mathtools_feeds(path: &str) -> Option<Feeds> {
    let f = path.strip_prefix("crates/mathtools/src/")?;
    let (remez, tables) = match f {
        "remez.rs" | "bin/remez.rs" => (true, false),
        "bessel_tables.rs" | "gamma_tables.rs" | "special_tables.rs" | "bin/tables.rs" => (false, true),
        "lib.rs" => (true, true),
        _ if f.starts_with("mp/") && f.ends_with(".rs") => (true, true),
        _ => return None,
    };
    Some(Feeds { remez, tables })
}

const MATH_EXPORTS_CRATE: &str = "niji-boundary";
const MATH_CRATE: &str = "niji-math";
const MATH_TSV: &str = "crates/boundary/src/posix/s10_math.tsv";
const MATH_GEN: &str = "crates/boundary/src/posix/s10_math_gen.rs";
const MATH_FITS: &str = "crates/math/fits/";
const MATH_TABLES_GEN: &str = "crates/mathtools/src/tables.rs";

/// XTASK-AFFECTED-MATH-2: the fit files of the tree, `crates/math/fits/<name>.fit` (no subdirectory).
fn fit_files(root: &Path) -> BTreeSet<String> {
    let Ok(dir) = fs::read_dir(root.join(MATH_FITS)) else { return BTreeSet::new() };
    dir.filter_map(Result::ok).filter_map(|e| e.file_name().into_string().ok()).filter(|n| n.ends_with(".fit")).map(|n| format!("{MATH_FITS}{n}")).collect()
}

/// XTASK-AFFECTED-MATH (ruling #3188): the generated math files that map to the math suites instead of FULL. Only these
/// exact files: the math fits (`crates/math/fits/`), any other `*_gen.rs` and a file in a subdirectory of `coeffs/` or
/// `adapter/` keep escalating. `cargo xtask math-gen --check` / `tables --check` prove the generated files match their
/// inputs; the selected suites prove what the exports do. XTASK-AFFECTED-MATH-2 (ruling #3204): a fit file
/// `crates/math/fits/<name>.fit` (not a subdirectory, not the `.py` table scripts) and exactly the tables generator
/// `crates/mathtools/src/tables.rs` map too (`remez --check` / `tables --check` / `kernel-index --check`).
fn math_class(path: &str) -> Option<Class> {
    if path == MATH_TSV || path == MATH_GEN {
        return Some(Class::MathWiring);
    }
    if path.strip_prefix("csys/src/adapter/math_").is_some_and(|f| f.ends_with(".c") && !f.contains('/')) {
        return Some(Class::MathWiring);
    }
    if path.strip_prefix("crates/math/src/coeffs/").is_some_and(|f| f.ends_with(".rs") && !f.contains('/')) {
        return Some(Class::MathCoeffs);
    }
    if path.strip_prefix(MATH_FITS).is_some_and(|f| f.ends_with(".fit") && !f.contains('/')) {
        return Some(Class::MathFit);
    }
    if path == MATH_TABLES_GEN {
        return Some(Class::MathTables);
    }
    mathtools_feeds(path).map(Class::MathToolFeed)
}

/// xtask modules that only implement report or audit commands: (module, the xtask commands to
/// run when it changes). `policy.rs` (purity, unsafe-audit, csys-audit) runs in every selection
/// anyway. A module here must not be used by another xtask module outside this table, `main.rs`
/// and this command (the unit test `audit_modules_are_leaves` checks it); every other xtask
/// change escalates to FULL.
const XTASK_AUDITS: &[(&str, &[&str])] = &[
    ("xtask/src/policy.rs", &[]),
    ("xtask/src/forkalloc.rs", &[]),
    ("xtask/src/fs_order.rs", &[]),
    // `cargo xtask plants` only (ruling #2993): no other command or gate step runs it.
    ("xtask/src/plants.rs", &[]),
    // PLANTS-REBUILD-ONLY-NEEDED: the test-reach walk of `cargo xtask plants`, used by plants.rs only.
    ("xtask/src/plants/reach.rs", &[]),
    // PLANTS-COPY-RESET-OUTPUTS: the copy's reset after each plant, used by plants.rs only.
    ("xtask/src/plants/reset.rs", &[]),
    ("xtask/src/symgap.rs", &["symgap"]),
    ("xtask/src/status.rs", &["status"]),
    ("xtask/src/schedule.rs", &["status"]),
];

/// XTASK-AFFECTED-XTASK: xtask modules (a file `xtask/src/<m>.rs` or a directory `xtask/src/<m>/`) that neither build
/// the products, nor generate their sources, nor run the test suites: the record and view tools, the source checks of
/// `cargo xtask static`, and the bench and report commands no gate step runs. A change to one selects the xtask unit
/// tests, the xtask clippy and `cargo xtask static` (which runs every check that uses it), not FULL. Each must be
/// named only by `main.rs`, this command, another module of this table or [`XTASK_AUDITS`], or a use listed in
/// [`XTASK_TOOL_USES`] (the unit test `tool_modules_stay_off_the_product_path` checks it, and that the full gate's
/// own steps call none of them outside `cargo xtask static`). Every other xtask module still escalates to FULL: the
/// product build (`so`, `hottext`, `coldbss`, `layout`, ...), the generators, the test runners and `main.rs`.
const XTASK_TOOLS: &[(&str, &str)] = &[
    ("records", "the decision, compat and saturation records and their views (static: records, records-gen)"),
    ("kernel_index", "the generated KERNELS.md view (static: tables-fresh)"),
    ("register", "the saturation register check (static: register)"),
    ("compat_ids", "the compat id check (static: compat-ids)"),
    ("table_keys", "the table key check of spec/tools/table_keys.tsv (static: table-keys)"),
    ("abi_versions", "the versions tables against their additions and reference digest (static: abi-versions)"),
    ("abi_prototypes", "the prototypes table against its additions and reference digest (static: abi-prototypes)"),
    ("abi_additions", "the layouts and enumerators tables against their hand-kept additions (static: abi-additions)"),
    ("codemap", "the code map view (static: codemap)"),
    ("compat_plan", "the compat dispatch table check (static: compat-plan)"),
    ("compatprobe", "the compat probe list check (static: compat-probes)"),
    ("privpaths", "the private paths check (static: private-paths)"),
    ("oldname", "the former-name check (static: old-name)"),
    ("locks", "the lock file freshness check (static: lock-fresh)"),
    ("fuzz", "the fuzz harness build check (static: fuzz-check)"),
    ("arch", "the architecture seam audit (static: arch-audit); `arch-check` is not a gate step"),
    ("bench", "`cargo xtask bench`, not a gate step"),
    ("benchrows", "`cargo xtask bench-rows`, not a gate step"),
    ("startpair", "`cargo xtask startup-pair`, not a gate step"),
    ("benchstage", "`cargo xtask bench --stage`, not a gate step"),
    ("abbench", "the A/B bench driver of `cargo xtask bench`, not a gate step"),
    ("sweep", "`cargo xtask sweep`, not a gate step"),
    ("repro", "`cargo xtask repro`, not a gate step"),
    ("symcov", "`cargo xtask symcov`, a report, not a gate step"),
    // XTASK-AFFECTED-LONGSWEEPS (#5145): the registration table of the long sweeps. Its unit tests check the rows
    // against each other, and `static` (long-sweeps) checks them against the tests of `crates/*/{src,tests}`: every
    // ignored or environment-scaled test is a row or a NOT_SWEEPS entry, every row names a test that exists and a
    // package that builds it. The nightly run of the sweeps themselves is not a step of the ordinary gate.
    ("longsweeps", "the long sweep registration (static: long-sweeps); the sweeps run only in the nightly and release runs"),
    ("float_casts", "the float cast source check (static: float-casts)"),
    // PRECHECK-WASTE-CHECKS: the measure-site reasons (static: measure-sites) and the counted waste rows, which only
    // `cargo xtask precheck` (through main.rs) and `cargo xtask waste-counts` run.
    ("waste", "the waste checks (static: measure-sites; precheck: waste-counts), not a gate step"),
    // UTIL-HARNESS: the utilities' transcript harness; its own tests are the xtask unit tests and xtask/tests/transcripts.rs.
    ("transcript", "`cargo xtask transcript`, the utilities' transcript harness, not a gate step"),
];

/// XTASK-AFFECTED-XTASK: the uses of an [`XTASK_TOOLS`] module from a module that escalates to FULL, each a call that
/// only a check of `cargo xtask static` or `cargo xtask precheck` makes, never a step of the full gate: (user, tool
/// module, why). Read by the unit test only.
#[cfg(test)]
const XTASK_TOOL_USES: &[(&str, &str, &str)] = &[
    ("math", "kernel_index", "`math::run_tables` ends with the kernel index (KERNELS.md, a view), which static runs as tables-fresh"),
    ("math", "records", "the same call's `records::in_place_env` switch"),
    ("trace", "records", "`trace::run` reads the decision ids; static runs trace"),
    ("precheck", "records", "`train_owned_verdict` reads the views for its note's hint; only `cargo xtask precheck` runs it, and its test is an xtask unit test"),
    ("coverage", "fuzz", "the fuzz library's test set runs on the fuzz workspace's pinned nightly (`fuzz::nightly_cargo`), as the gate's fuzz-check does"),
];

/// The xtask module a source path belongs to: `xtask/src/<m>.rs` or `xtask/src/<m>/...` gives `<m>`.
fn xtask_module(path: &str) -> Option<&str> {
    let rest = path.strip_prefix("xtask/src/")?;
    match rest.split_once('/') {
        Some((m, _)) => Some(m),
        None => rest.strip_suffix(".rs"),
    }
}

/// GATE-VALIDATION-SH-TESTS (D-X.54): the self-tests of the workload scripts under `validation/`. Each runs as
/// `bash <path>` from the tree root, needs no build, and ends 0 with a pass line or 1 (`wl_mtmem_test.sh` runs a real
/// `strace` of a threaded `sort` and exits 0 with SKIP when either is absent). Seconds each (measured on an 8-thread
/// host: 0.05 s, 0.2 s and 15 s).
const VALIDATION_RUN_TEST: &str = "validation/wl_run_test.sh";
const VALIDATION_STATS_TEST: &str = "validation/wl_stats_test.sh";
const VALIDATION_MTMEM_TEST: &str = "validation/wl_mtmem_test.sh";
/// WL-PREP-RELEASE-PROFILE: the products profile and cache key of `wl_lock.sh` (a stand-in `cargo`, no build; 0.1 s).
const VALIDATION_LOCK_TEST: &str = "validation/wl_lock_test.sh";
/// WL-DYNAMIC-GATE (D-X.141): the INVIOLABLE workload verdict, its held rows' ratchet and wl_count's call of it
/// (fixture logs, no build; under a second).
const VALIDATION_VERDICT_TEST: &str = "validation/wl_verdict_test.sh";
/// WL-NIGHTLY-1121: the kit table's output column against wl_known_diffs.tsv (fixture rows, no build; under a second).
const VALIDATION_KITS_TEST: &str = "validation/wl_kits_test.sh";
/// MEASURE-LOADER-PROOF: the check that libniji's loader starts a measured dynamic program (builds the tool and host
/// programs with cc; with target/niji built, also libniji's loader against the host's; about a second).
const VALIDATION_LOADER_PROOF_TEST: &str = "validation/loader_proof_test.sh";
pub(crate) const VALIDATION_SELF_TESTS: &[&str] = &[
    VALIDATION_RUN_TEST,
    VALIDATION_STATS_TEST,
    VALIDATION_MTMEM_TEST,
    VALIDATION_LOCK_TEST,
    VALIDATION_VERDICT_TEST,
    VALIDATION_KITS_TEST,
    VALIDATION_LOADER_PROOF_TEST,
];

/// GATE-VALIDATION-SH-TESTS: a `validation/` script -> the self-tests that exercise it (each self-test also covers
/// itself). A change to a script here selects those self-tests in every tier. `wl_run.sh` and `wl_count_run.sh` are
/// covered only where the self-tests read them (that they source the shared classifier and pass the thread flag).
const VALIDATION_COVERED: &[(&str, &[&str])] = &[
    // The syscall verdict: sourced by wl_run_test.sh, and by wl_stats.sh (which the other two source).
    ("validation/wl_syscls.sh", &[VALIDATION_RUN_TEST, VALIDATION_STATS_TEST, VALIDATION_MTMEM_TEST]),
    ("validation/wl_stats.sh", &[VALIDATION_STATS_TEST, VALIDATION_MTMEM_TEST]),
    ("validation/wl_run.sh", &[VALIDATION_RUN_TEST]),
    ("validation/wl_count_run.sh", &[VALIDATION_STATS_TEST]),
    (VALIDATION_RUN_TEST, &[VALIDATION_RUN_TEST]),
    (VALIDATION_STATS_TEST, &[VALIDATION_STATS_TEST]),
    (VALIDATION_MTMEM_TEST, &[VALIDATION_MTMEM_TEST]),
    // The products profile and the cache key every lab script reads the products and kits by.
    ("validation/wl_lock.sh", &[VALIDATION_LOCK_TEST]),
    // The dynamic kit's ELF helper (WL-DYNAMIC-KIT): wl_lock_test.sh section 7 links a program and retargets it.
    ("validation/wl_dynlink.py", &[VALIDATION_LOCK_TEST]),
    (VALIDATION_LOCK_TEST, &[VALIDATION_LOCK_TEST]),
    // The INVIOLABLE workload verdict (WL-DYNAMIC-GATE): the verdict, the held rows and wl_count's call of the verdict.
    ("validation/wl_verdict.py", &[VALIDATION_VERDICT_TEST]),
    ("validation/wl_holds.tsv", &[VALIDATION_VERDICT_TEST]),
    ("validation/wl_count.sh", &[VALIDATION_VERDICT_TEST]),
    (VALIDATION_VERDICT_TEST, &[VALIDATION_VERDICT_TEST]),
    // The kit table's output column (WL-NIGHTLY-1121): a differing output is checked against the accepted list.
    ("validation/wl_kits.py", &[VALIDATION_KITS_TEST]),
    ("validation/wl_known_diffs.tsv", &[VALIDATION_KITS_TEST]),
    (VALIDATION_KITS_TEST, &[VALIDATION_KITS_TEST]),
    // The loader proof every dynamic measurement makes (wl_kits.sh, cargo xtask bench's libniji dynamic column).
    ("validation/loader_proof.c", &[VALIDATION_LOADER_PROOF_TEST]),
    // Its call site in wl_kits.sh (section 5 runs the real script beside stand-ins: a refusal measures nothing).
    ("validation/wl_kits.sh", &[VALIDATION_LOADER_PROOF_TEST]),
    (VALIDATION_LOADER_PROOF_TEST, &[VALIDATION_LOADER_PROOF_TEST]),
];

/// GATE-VALIDATION-SH-TESTS: the `validation/wl_*.sh` scripts with no self-test the gate can run, each with why. The
/// unit test `every_validation_wl_script_is_mapped` fails for a `wl_*.sh` script in neither table, so a new script
/// needs a decision (a self-test, or a row here) before it lands.
const VALIDATION_UNCOVERED: &[(&str, &str)] = &[
    ("validation/wl_alloctrace.sh", "lab driver (runs a workload under gdb on a build host); no self-test"),
    ("validation/wl_alloctrace_run.sh", "host side of wl_alloctrace.sh; no self-test"),
    ("validation/wl_attr.sh", "workload gate attribution step on a timing host; no self-test"),
    ("validation/wl_base.sh", "BASE checkout helper of the lab tools; no self-test"),
    ("validation/wl_dyncc.sh", "link driver of the libniji-dynamic kit (needs built shared products); no self-test"),
    ("validation/wl_entries.sh", "lab driver of wl_entries_run.sh; no self-test"),
    ("validation/wl_entries_run.sh", "host side of the entry-point counts (needs the built kits); no self-test"),
    ("validation/wl_fallback.sh", "lab queueing fallback; no self-test"),
    ("validation/wl_gate.sh", "the workload gate driver (lab hosts); no self-test"),
    ("validation/wl_install.sh", "installs the lab tools on a host; no self-test"),
    ("validation/wl_launch.sh", "detached lab launcher; no self-test"),
    ("validation/wl_local.sh", "role-directory variant of the lab drivers; no self-test"),
    ("validation/wl_percall.sh", "its check wl_percall_tunables_test.sh is a lab count job (built products, minutes), not a gate step"),
    ("validation/wl_percall_run.sh", "host side of wl_percall.sh (built products); no self-test"),
    ("validation/wl_percall_tunables_test.sh", "a lab count job (built products, minutes), not a gate step"),
    ("validation/wl_prep.sh", "workload gate step 1 (products, kits) on a lab host; no self-test"),
    ("validation/wl_prime_base.sh", "puts a BASE source on a lab host; no self-test"),
    ("validation/wl_shapes.sh", "lab driver of wl_shapes_run.sh; no self-test"),
    ("validation/wl_shapes_run.sh", "host side of the argument-shape counts (needs the built kits); no self-test"),
    ("validation/wl_stakes.sh", "lab pipeline over wl_shapes and wl_percall; no self-test"),
    ("validation/wl_stats_plants.sh", "the plants runner of the covered self-tests (it mutates copies and expects them to fail)"),
    ("validation/wl_trace.sh", "per-function trace of one call (built products, perf); no self-test"),
    ("validation/wl_workloads.sh", "the workload definitions (data read by the lab drivers); no self-test"),
];

fn validation_self_tests(path: &str) -> Option<&'static [&'static str]> {
    VALIDATION_COVERED.iter().find(|(s, _)| *s == path).map(|(_, t)| *t)
}

/// AFFECTED-COVERAGE: a data file outside every crate that code reads, and what its change selects: the code naming
/// it as a path (`readers_of`), the files whose mapping it takes (a generated source made from it: the generator's
/// `--check` precheck proves the source still follows, [`GEN_PRECHECKS`]), and whether a C program of the products
/// compiles it (then `cargo xtask so` builds them).
pub struct DataFile {
    /// The file, or a directory ending in `/`.
    pub path: &'static str,
    pub as_if: &'static [&'static str],
    pub products: bool,
    pub why: &'static str,
}

/// The data files ([`DataFile`]); before AFFECTED-COVERAGE both escalated to FULL (#7313).
pub const DATA_FILES: &[DataFile] = &[
    DataFile { path: "csys/util/iconv-names.h", as_if: &[], products: true, why: "the `iconv` utility's list of names (`iconv -l`): the test that compares it with the library's table, and the products build that compiles the utility" },
    DataFile { path: "spec/encoding/reference/", as_if: &["crates/core/src/iconv/cjk_tables.rs"], products: false, why: "the reference variants of the CJK sets, the input of `cargo xtask encodings-gen` (its `--check` precheck): the iconv tests of the table made from them" },
];

/// AFFECTED-PACKAGING-LD (D-X.196): the extensions of a linker script, version script or export list.
const LINKER_INPUT_EXTS: [&str; 4] = [".map", ".ld", ".lds", ".version"];

/// AFFECTED-PACKAGING-LD: a linker input of a crate's link (the products' scripts and lists): one of
/// [`LINKER_INPUT_EXTS`] under `crates/`. The same extensions elsewhere belong to their directory's rule: the
/// packages' `libc.so`/`libm.so` scripts `tools/deb/<flavour>/*.ld` are the packaging checks' (`TOOL_REACH`), a
/// conformance helper's version script `conformance/c/helpers/*.map` every conformance program's (rule 3), a file
/// under `csys/` is csys's; an unknown directory stays FULL as any unknown path.
fn crate_linker_input(path: &str) -> bool {
    path.starts_with("crates/") && LINKER_INPUT_EXTS.iter().any(|e| path.ends_with(e))
}

/// Build configuration: a package's build script, a manifest or lock file, the toolchain file, clippy's or cargo's
/// configuration. AFFECTED-PACKAGING-LD: a build script is cargo's `build.rs` at a package root (`crates/<c>/build.rs`,
/// `xtask/build.rs`); a `build.rs` under a target directory (`src/`, `tests/`, `examples/`, `benches/`), such as
/// niji-locale's `src/build.rs` module, is a source file of that target.
fn build_config(path: &str) -> bool {
    let file = path.rsplit('/').next().unwrap_or(path);
    let script = file == "build.rs" && !path.split('/').any(|c| matches!(c, "src" | "tests" | "examples" | "benches"));
    script || file == "Cargo.toml" || file == "Cargo.lock" || file.starts_with("rust-toolchain") || file == "clippy.toml" || path.starts_with(".cargo/")
}

fn classify(path: &str) -> Option<Class> {
    let file = path.rsplit('/').next().unwrap_or(path);
    if let Some(d) = DATA_FILES.iter().find(|d| if d.path.ends_with('/') { path.starts_with(d.path) } else { path == d.path }) {
        return Some(Class::Data(d));
    }
    if let Some(tests) = validation_self_tests(path) {
        return Some(Class::ValidationScript(tests));
    }
    if let Some((_, why)) = VALIDATION_UNCOVERED.iter().find(|(s, _)| *s == path) {
        return Some(Class::Nothing(why));
    }
    let full = |why: &'static str| Some(Class::Full(why));
    if path == "xtask/src/affected.rs" {
        return Some(Class::XtaskOwn);
    }
    if let Some((_, cmds)) = XTASK_AUDITS.iter().find(|(m, _)| *m == path) {
        return Some(Class::XtaskAudit(cmds));
    }
    if let Some(c) = math_class(path) {
        return Some(c);
    }
    if path.starts_with("records/") {
        return Some(Class::Records);
    }
    if path == LAYOUT_CONSUMERS[0] {
        return Some(Class::LayoutManifest);
    }
    // XTASK-AFFECTED-XTASK-TESTS (D-X.41): xtask's integration tests run only under `cargo test -p xtask`; no gate
    // step executes them.
    if path.starts_with("xtask/tests/") {
        return Some(Class::XtaskTestCode);
    }
    // XTASK-AFFECTED-XTASK: a tool module off the product path (the table's unit test keeps it so).
    if path.ends_with(".rs") && xtask_module(path).is_some_and(|m| XTASK_TOOLS.iter().any(|(t, _)| *t == m)) {
        return Some(Class::XtaskTool);
    }
    if path.starts_with("xtask/") {
        return full("xtask (its commands are part of the gate)");
    }
    if path.starts_with("csys/src/") && path.ends_with(".S") {
        return None;
    }
    if path.ends_with(".S") && (path.starts_with("csys/start/") || path == "csys/owner/owner.S") {
        return Some(Class::CrtObject);
    }
    if path.starts_with("csys/") {
        return full("csys/ (the C layer under everything; only its assembly sources are mapped)");
    }
    if path.starts_with("crates/abi/") {
        return full("crates/abi (the ABI types every crate shares)");
    }
    // Before the build configuration: `fuzz/` is a workspace of its own (excluded from the root one), so its
    // `Cargo.toml`, `Cargo.lock` and toolchain file reach no gated crate; `fuzz-check` covers them (#4338).
    if path.starts_with("fuzz/") {
        return Some(Class::Nothing("not part of the test gate (bench, fuzz and validation have their own commands)"));
    }
    if build_config(path) {
        return full("build configuration");
    }
    if matches!(path, "spec/clauses.tsv" | "spec/symbols.tsv" | "spec/primitives.tsv") || path.starts_with("spec/abi/") || path.starts_with("spec/unicode/") || path.starts_with("include/") || path.starts_with("libc-include/") || path.starts_with("headers/") {
        return full("generated table or its input");
    }
    if file.ends_with("_gen.rs") || file == "tables.rs" || file == "builtin_items.rs" || path.starts_with("crates/math/fits/") || path.starts_with("crates/math/src/coeffs/") {
        return full("generated source");
    }
    if path.starts_with("crates/libc-so/") || path.starts_with("crates/libm-so/") || path.starts_with("crates/native/link/") {
        return full("a product crate or its linker input");
    }
    if crate_linker_input(path) || path.starts_with("scripts/") {
        return full("linker or export list, or a script");
    }
    if path == "conformance/README.md" {
        return Some(Class::Docs);
    }
    if path == "conformance/run.sh" || path.starts_with("conformance/tools/") {
        return Some(Class::AllConf);
    }
    // XTASK-AFFECTED-DOCS-PATHS: `results/` (timing and sweep tables) and the prose under `spec/` (`*.md`: the errata,
    // `spec/security/`) join the docs; `docs_readers` then selects whatever names the file in code.
    if path.starts_with("docs/") || path.starts_with("plan/") || path.starts_with("handoff/") || path.starts_with("results/") || path.starts_with("spec/behaviour/") || path == "spec/schedule.tsv" || path.starts_with("spec/tools/") || (path.starts_with("spec/") && path.ends_with(".md")) || path.starts_with("tools/") || path.starts_with(WEBSITE_DIR) || (!path.contains('/') && path.ends_with(".md")) || file.starts_with("LICENSE") || file == ".gitignore" {
        return Some(Class::Docs);
    }
    if path.starts_with("bench/") || path.starts_with("benchmarks/") {
        return Some(Class::XtaskData);
    }
    if path.starts_with("validation/") {
        return Some(Class::Nothing("not part of the test gate (bench, fuzz and validation have their own commands)"));
    }
    None
}

/// XTASK-AFFECTED-XTASK-TESTS (D-X.41): does the change to xtask source `f` stay inside its test module? Needs the
/// base diff (`Repo::xtask_diff`) and the file's current text; anything missing is "no" (FULL).
fn xtask_test_only(repo: &Repo, f: &str) -> bool {
    if !(f.starts_with("xtask/src/") && f.ends_with(".rs")) {
        return false;
    }
    let Some(diff) = repo.xtask_diff.as_deref() else { return false };
    let Some((_, text)) = repo.xtask_texts.iter().find(|(p, _)| p == f) else { return false };
    test_module_change(diff, f, text)
}

/// The 1-based line range strictly inside the file's test module: a column-0 `#[cfg(test)]` line, then a column-0
/// `mod <name> {` line, up to the first column-0 `}` line, after which only blank lines may follow (the module ends
/// the file, so a lookalike inside a string literal of the code above is never taken for it). `None`: no such module.
fn test_module_interior(text: &str) -> Option<(usize, usize)> {
    let lines: Vec<&str> = text.lines().collect();
    for i in (0..lines.len()).filter(|&i| lines[i] == "#[cfg(test)]") {
        if !lines.get(i + 1).is_some_and(|m| m.starts_with("mod ") && m.ends_with(" {")) {
            continue;
        }
        let close = (i + 2..lines.len()).find(|&j| lines[j] == "}")?;
        if lines[close + 1..].iter().all(|l| l.trim().is_empty()) {
            // 0-based i is the attribute and i+1 the `mod` line: the body is 1-based i+3 ..= close.
            return Some((i + 3, close));
        }
    }
    None
}

/// Whether `diff` (`git diff -U0`) changes `file` (current text `text`) only inside its test module: the file has one
/// plain modification section (no new, deleted, renamed or binary file), every hunk's new lines (for a pure deletion,
/// the lines on both sides of it) lie strictly inside the module, and no added or removed line starts at column 0
/// (which could open, close or move the module or an item around it). Anything else is "no": FULL, as before.
fn test_module_change(diff: &str, file: &str, text: &str) -> bool {
    let Some((lo, hi)) = test_module_interior(text) else { return false };
    let inside = |n: usize| (lo..=hi).contains(&n);
    let header = format!("diff --git a/{file} b/{file}");
    let mut sections = diff.split("\ndiff --git ").enumerate().map(|(k, s)| if k == 0 { s.to_string() } else { format!("diff --git {s}") });
    let Some(sec) = sections.find(|s| s.lines().next() == Some(header.as_str())) else { return false };
    if sections.any(|s| s.lines().next() == Some(header.as_str())) {
        return false;
    }
    let mut hunks = 0;
    for l in sec.lines().skip(1) {
        if l.starts_with("new file") || l.starts_with("deleted file") || l.starts_with("rename ") || l.starts_with("copy ") || l.starts_with("Binary ") || l.starts_with("old mode") || l.starts_with("similarity") {
            return false;
        }
        // Header lines come before the first hunk only (after it, `--- x` is a removed line `-- x`).
        if (hunks == 0 && (l.starts_with("--- ") || l.starts_with("+++ ") || l.starts_with("index "))) || l.starts_with('\\') {
            continue;
        }
        if let Some(h) = l.strip_prefix("@@ ") {
            let Some(new) = h.split_whitespace().find_map(|w| w.strip_prefix('+')) else { return false };
            let (start, count) = new.split_once(',').map_or((new, "1"), |(s, c)| (s, c));
            let (Ok(start), Ok(count)) = (start.parse::<usize>(), count.parse::<usize>()) else { return false };
            let ok = if count == 0 { inside(start) && inside(start + 1) } else { inside(start) && inside(start + count - 1) };
            if !ok {
                return false;
            }
            hunks += 1;
        } else if let Some(body) = l.strip_prefix('+').or_else(|| l.strip_prefix('-')) {
            if body.chars().next().is_some_and(|c| !c.is_whitespace()) {
                return false;
            }
        } else {
            return false;
        }
    }
    hunks > 0
}

/// AFFECTED-LAYOUT-ROWS: one line of a generated entry table ([`ENTRY_TABLES`]), as `cargo xtask abi-gen` writes it.
/// Anything the generator does not write for an entry is `Other` (code, a constant, a macro, an inner attribute).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EntryLine<'a> {
    Blank,
    /// A line comment or doc comment (`//`, `//!`, `///`, indented `///`): no code.
    Comment,
    /// `#[repr(C)]`, `#[repr(C, packed)]`, `#[repr(C, align(<digits>))]`, `#[repr(transparent)]`, `#[derive(Clone, Copy)]`.
    Attr,
    /// `pub struct <name> {` or `pub union <name> {`.
    Open(&'a str),
    /// `pub struct <name>(pub <type>);`
    Newtype(&'a str),
    /// `    pub <field>: <type>,`
    Member,
    /// `}` at column 0.
    Close,
    Other,
}

fn is_ident(s: &str) -> bool {
    s.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_') && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// A member type of an entry table: a type name, or `[<type>; <decimal digits>]`. A length that is a constant or an
/// expression (`[u8; N]`, `[u8; 4 + 4]`) is not one: other code can define or share it.
fn entry_type(s: &str) -> bool {
    match s.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
        Some(inner) => inner.rsplit_once("; ").is_some_and(|(t, n)| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) && entry_type(t)),
        None => is_ident(s),
    }
}

fn entry_line(l: &str) -> EntryLine<'_> {
    if l.trim().is_empty() {
        return EntryLine::Blank;
    }
    if l.starts_with("//") || l.starts_with("    ///") {
        return EntryLine::Comment;
    }
    if l == "}" {
        return EntryLine::Close;
    }
    if matches!(l, "#[repr(C)]" | "#[repr(C, packed)]" | "#[repr(transparent)]" | "#[derive(Clone, Copy)]")
        || l.strip_prefix("#[repr(C, align(")
            .and_then(|r| r.strip_suffix("))]"))
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
    {
        return EntryLine::Attr;
    }
    if let Some(n) = l.strip_prefix("pub struct ").or_else(|| l.strip_prefix("pub union ")).and_then(|r| r.strip_suffix(" {"))
        && is_ident(n) {
            return EntryLine::Open(n);
        }
    if let Some((n, t)) = l.strip_prefix("pub struct ").and_then(|r| r.strip_suffix(");")).and_then(|r| r.split_once("(pub "))
        && is_ident(n) && entry_type(t) {
            return EntryLine::Newtype(n);
        }
    if let Some((f, t)) = l.strip_prefix("    pub ").and_then(|r| r.strip_suffix(',')).and_then(|r| r.split_once(": "))
        && is_ident(f.strip_prefix("r#").unwrap_or(f)) && entry_type(t) {
            return EntryLine::Member;
        }
    EntryLine::Other
}

/// The entry each line of an entry table belongs to (0-based lines): an entry's attribute lines, its `pub struct`
/// or `pub union` line, its members and its closing `}`, or its one newtype line. Lines outside every entry: `None`.
fn entry_of_lines(lines: &[&str]) -> Vec<Option<String>> {
    let mut out = vec![None; lines.len()];
    let mut open: Option<&str> = None;
    let mut pending: Vec<usize> = Vec::new();
    for (i, l) in lines.iter().enumerate() {
        let kind = entry_line(l);
        if let Some(n) = open {
            out[i] = Some(n.to_string());
            if kind == EntryLine::Close {
                open = None;
            }
            continue;
        }
        match kind {
            EntryLine::Attr => pending.push(i),
            EntryLine::Open(n) | EntryLine::Newtype(n) => {
                for p in pending.drain(..).chain([i]) {
                    out[p] = Some(n.to_string());
                }
                if matches!(kind, EntryLine::Open(_)) {
                    open = Some(n);
                }
            }
            EntryLine::Comment if l.starts_with("///") => {}
            _ => pending.clear(),
        }
    }
    out
}

/// AFFECTED-LAYOUT-ROWS: the entries a base diff (`git diff -U0`) changes in entry table `file` (current text `text`),
/// when it changes only entries: the file has one plain modification section (no new, deleted, renamed, copied or
/// binary file, no mode change), the `+` lines are the current text's lines where the hunks say (a stale diff is not
/// trusted), and every added or removed line is a line the generator writes for an entry ([`entry_line`]) that lies
/// inside an entry of its text (the current text for `+`, the base text rebuilt from the diff for `-`), or a blank or
/// comment line. Each changed entry adds its name, and every entry whose members name a changed entry adds its own
/// (to the fixpoint: a containing type's layout changes with it). `None`: anything else (code, a constant, a macro,
/// an attribute outside an entry, an unreadable diff): the caller selects by the module, as before.
fn entry_change(diff: &str, file: &str, text: &str) -> Option<BTreeSet<String>> {
    let header = format!("diff --git a/{file} b/{file}");
    let mut sections = diff.split("\ndiff --git ").enumerate().map(|(k, s)| if k == 0 { s.to_string() } else { format!("diff --git {s}") });
    let sec = sections.find(|s| s.lines().next() == Some(header.as_str()))?;
    if sections.any(|s| s.lines().next() == Some(header.as_str())) {
        return None;
    }
    let new: Vec<&str> = text.lines().collect();
    // Hunks: (new start, new count, removed lines, added lines), in file order.
    let mut hunks: Vec<(usize, usize, Vec<&str>, Vec<&str>)> = Vec::new();
    for l in sec.lines().skip(1) {
        if let Some(h) = l.strip_prefix("@@ ") {
            let new_part = h.split(' ').nth(1)?.strip_prefix('+')?;
            let (s, c) = new_part.split_once(',').unwrap_or((new_part, "1"));
            hunks.push((s.parse().ok()?, c.parse().ok()?, Vec::new(), Vec::new()));
        } else if hunks.is_empty() && (l.starts_with("--- ") || l.starts_with("+++ ") || l.starts_with("index ")) || l.starts_with('\\') {
            continue;
        } else if let Some(body) = l.strip_prefix('-') {
            hunks.last_mut()?.2.push(body);
        } else {
            // Anything but an added line (`new file`, `deleted file`, `rename`, `copy`, `Binary`, a mode line, a line
            // no -U0 hunk has) is not a plain modification: None.
            let body = l.strip_prefix('+')?;
            hunks.last_mut()?.3.push(body);
        }
    }
    if hunks.is_empty() {
        return None;
    }
    // The base text: the current lines with each hunk's added lines replaced by its removed ones. Old line numbers of
    // the removed lines are kept to find their entries in it.
    let mut old: Vec<&str> = Vec::new();
    let mut removed_at: Vec<usize> = Vec::new();
    let mut next = 0usize; // 0-based index of the next current line not yet copied
    for (start, count, minus, plus) in &hunks {
        // `-U0`: a hunk that adds nothing names the line before the removal (0: the start of the file).
        let at = if *count == 0 { *start } else { start.checked_sub(1)? };
        if at < next || at + count > new.len() || plus.len() != *count || new[at..at + count] != plus[..] {
            return None;
        }
        old.extend_from_slice(&new[next..at]);
        removed_at.extend(old.len()..old.len() + minus.len());
        old.extend(minus.iter().copied());
        next = at + count;
    }
    old.extend_from_slice(&new[next..]);
    let (new_of, old_of) = (entry_of_lines(&new), entry_of_lines(&old));
    let mut names: BTreeSet<String> = BTreeSet::new();
    let mut take = |l: &str, entry: &Option<String>| -> Option<()> {
        match (entry_line(l), entry) {
            (EntryLine::Other, _) => None,
            (_, Some(n)) => {
                names.insert(n.clone());
                Some(())
            }
            (EntryLine::Blank | EntryLine::Comment, None) => Some(()),
            _ => None,
        }
    };
    for &i in &removed_at {
        take(old[i], &old_of[i])?;
    }
    for (start, count, ..) in hunks.iter().filter(|h| h.1 > 0) {
        for i in start - 1..start - 1 + count {
            take(new[i], &new_of[i])?;
        }
    }
    // Containing entries, in the current text: an entry whose member or newtype line names a changed entry.
    loop {
        let mut grew = false;
        for (i, l) in new.iter().enumerate() {
            let Some(n) = &new_of[i] else { continue };
            if names.contains(n) || !matches!(entry_line(l), EntryLine::Member | EntryLine::Newtype(_)) {
                continue;
            }
            // Every word of the line: its types, and a field that shares a changed entry's name (more, never less).
            if l.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).any(|w| names.contains(w)) {
                names.insert(n.clone());
                grew = true;
            }
        }
        if !grew {
            return Some(names);
        }
    }
}

/// Whether `text` names `word` as a whole identifier (not as part of a longer one).
fn names_word(text: &str, word: &str) -> bool {
    let b = text.as_bytes();
    let id = |c: u8| c.is_ascii_alphanumeric() || c == b'_';
    text.match_indices(word).any(|(i, _)| (i == 0 || !id(b[i - 1])) && b.get(i + word.len()).is_none_or(|&c| !id(c)))
}

/// The selection for a set of changed files (paths relative to the repository root, `/`).
#[cfg(test)]
pub fn select(repo: &Repo, files: &[String]) -> Selection {
    select_opts(repo, files, false)
}

/// `products`: follow no edge through a module compiled only under a test cfg (what a product can change).
/// The escalations stay FULL here (`bench-rows` reads them as "cannot narrow to rows"); only [`select_tier`] hands them
/// to the train.
pub fn select_opts(repo: &Repo, files: &[String], products: bool) -> Selection {
    select_with(repo, files, products, Tier::Wide, false)
}

/// The selection of a tier (GATE-TIER): `Direct` for per-fix gates, `Wide` the earlier rules, `Full` everything.
/// GATE-DEV-NO-FULL: in `Direct` and `Wide` an escalation is the train's ([`Selection::train`]), never FULL.
pub fn select_tier(repo: &Repo, files: &[String], tier: Tier) -> Selection {
    select_with(repo, files, false, tier, tier != Tier::Full)
}

fn select_with(repo: &Repo, files: &[String], products: bool, tier: Tier, train: bool) -> Selection {
    let mut sel = select_files(repo, files, products, tier);
    if train && !sel.full.is_empty() {
        sel.hand_to_train(repo, files);
    }
    sel
}

fn select_files(repo: &Repo, files: &[String], products: bool, tier: Tier) -> Selection {
    let mut sel = Selection { products, direct: tier == Tier::Direct, ..Selection::default() };
    if tier == Tier::Full {
        sel.full.push("--tier full: the landing gate's selection (everything)".to_string());
    }
    for f in files {
        let f = f.as_str();
        // The fuzz harnesses (a workspace of their own, not in `cargo test`) must still compile when a library
        // crate or they themselves change (HYGIENE-1); seeds and scripts cannot break the build.
        if (f.starts_with("crates/") && f.ends_with(".rs") && !f.contains("/tests/")) || (f.starts_with("fuzz/") && (f.ends_with(".rs") || f.ends_with("Cargo.toml") || f.ends_with("Cargo.lock") || f.ends_with("rust-toolchain.toml"))) {
            sel.xtask_cmds.insert("fuzz-check".to_string());
        }
        if f == "crates/boundary/src/ffi.rs" || f.starts_with("csys/include/") || f.starts_with("csys/src/machine/") {
            sel.k5 = true;
        }
        sel.gen_prechecks.extend(gen_prechecks_for(f).into_iter().map(String::from));
        // AFFECTED-COVERAGE: a test set no ordinary pass builds (a crate feature, the fuzz library) runs where it is
        // affected; the train runs every one (`cargo xtask test`, step `test-sets`).
        for r in crate::coverage::runs_for(f) {
            add(&mut sel.test_sets, r.id(), &format!("{f}: {}", r.why));
        }
        // XTASK-AFFECTED-LAYOUT: whatever else the file selects, a change linked into libc.a can move start-up pages.
        if repo.reaches_image(f) {
            sel.layout_tests(repo, f);
        }
        if f.starts_with("csys/include/") && f.ends_with(".h") && header_map(repo, f, &mut sel) {
            continue;
        }
        let class = match classify(f) {
            Some(Class::Full(_)) if xtask_test_only(repo, f) => Some(Class::XtaskTestCode),
            c => c,
        };
        match class {
            Some(Class::XtaskTestCode) => {
                sel.xtask_tests = true;
                add(&mut sel.clippy, "xtask".to_string(), &format!("{f} changed"));
                sel.xtask_cmds.insert("static".to_string());
                sel.notes.push(format!("{f}: xtask test code only (xtask unit tests, clippy, `cargo xtask static`; not FULL)"));
            }
            Some(Class::XtaskTool) => {
                sel.xtask_tests = true;
                add(&mut sel.clippy, "xtask".to_string(), &format!("{f} changed"));
                sel.xtask_cmds.insert("static".to_string());
                let why = xtask_module(f).and_then(|m| XTASK_TOOLS.iter().find(|(t, _)| *t == m)).map_or("", |(_, w)| *w);
                sel.notes.push(format!("{f}: an xtask tool module off the product path, {why} (xtask unit tests, clippy, `cargo xtask static`; not FULL)"));
            }
            Some(Class::Full(why)) => {
                if f.starts_with("xtask/") {
                    sel.xtask_tests = true;
                }
                sel.full.push(format!("{f}: {why}"));
            }
            Some(Class::Docs) => docs_readers(repo, f, &mut sel),
            Some(Class::Nothing(why)) => sel.notes.push(format!("{f}: {why}")),
            Some(Class::Data(d)) => {
                let mut readers = readers_of(repo, f, &format!("{f}: the source names the file"), &mut sel);
                for s in d.as_if {
                    ordinary_mapping(repo, s, &mut sel);
                    readers.push(format!("the mapping of {s}"));
                }
                if d.products {
                    sel.xtask_cmds.insert("so".to_string());
                    readers.push("`cargo xtask so`".to_string());
                }
                sel.notes.push(format!("{f}: {} ({}; not FULL)", d.why, readers.join(", ")));
            }
            Some(Class::ValidationScript(tests)) => {
                for t in tests {
                    add(&mut sel.scripts, t.to_string(), &format!("{f} changed"));
                }
                sel.notes.push(format!("{f}: a validation script with self-tests ({}; not FULL)", tests.join(", ")));
            }
            Some(Class::AllConf) => sel.all_conf(repo, &format!("{f}: every conformance program")),
            Some(Class::CrtObject) => crt_map(repo, f, &mut sel),
            Some(Class::Records) => {
                // XTASK-RECORD-READERS (D-X.209): the xtask tests that read records/ (a scan at selection time), not
                // the whole suite; a file another rule gives the whole suite to (`xtask_tests`) still gets it.
                sel.xtask_cmds.insert("static".to_string());
                let mut readers = Vec::new();
                for t in repo.targets.iter().filter(|t| names_path(&t.text, f)) {
                    add(&mut sel.tests, (t.krate.clone(), t.name.clone()), &format!("{f}: the source names the file"));
                    readers.push(format!("{}::{}", t.krate, t.name));
                }
                for n in repo.nodes.iter().filter(|n| names_path(&n.text, f)) {
                    add(&mut sel.libs, n.krate.clone(), &format!("{f}: the source names the file"));
                    readers.push(format!("lib:{}", n.krate));
                }
                if !sel.records_scanned {
                    sel.records_scanned = true;
                    // XTASK-DOC-READERS (D-X.219): beside the readers of a doc or data file, if any.
                    sel.xtask_readers.merge(record_readers(&repo.xtask_texts));
                }
                let r = &sel.xtask_readers;
                sel.notes.push(format!("{f}: a record or view input (`cargo xtask static` and the xtask tests that read records/: {} unit-test filters, {} integration targets{}; not FULL)", r.units.len(), r.itests.len(), readers.iter().map(|r| format!(", {r}")).collect::<String>()));
            }
            Some(Class::LayoutManifest) => {
                sel.xtask_tests = true;
                sel.xtask_cmds.insert("static".to_string());
                sel.xtask_cmds.insert(LAYOUT_CHECK.to_string());
                sel.notes.push(format!("{f}: the layout manifest (`cargo xtask {LAYOUT_CHECK}` on fresh products, `cargo xtask static`, the xtask unit tests; not FULL)"));
            }
            Some(Class::XtaskData) => {
                sel.xtask_tests = true;
                sel.notes.push(format!("{f}: bench data (the xtask unit tests read it)"));
            }
            Some(Class::XtaskOwn) => {
                sel.xtask_tests = true;
                sel.notes.push(format!("{f}: the affected command itself (its unit tests)"));
            }
            Some(Class::XtaskAudit(cmds)) => {
                sel.xtask_tests = true;
                add(&mut sel.clippy, "xtask".to_string(), &format!("{f} changed"));
                sel.xtask_cmds.extend(cmds.iter().map(|c| c.to_string()));
                sel.notes.push(format!("{f}: an audit/report module of xtask (xtask unit tests, clippy, the policy checks{})", cmds.iter().map(|c| format!(", `cargo xtask {c}`")).collect::<String>()));
            }
            Some(Class::MathWiring) => {
                sel.math_exports(repo, &format!("{f}: math export wiring"));
                sel.xtask_cmds.insert("math-gen --check".to_string());
                sel.notes.push(format!("{f}: math export wiring (the math export suites and `cargo xtask math-gen --check`, not FULL)"));
            }
            Some(Class::MathCoeffs) => {
                sel.math_coeffs(repo, f);
                sel.notes.push(format!("{f}: generated coefficients (niji-math's suites, the math export suites and `cargo xtask tables --check`, not FULL)"));
            }
            Some(Class::MathFit) if !repo.fits.contains(f) => sel.full.push(format!("{f}: a removed fit file (`cargo xtask remez --check` cannot check it)")),
            Some(Class::MathFit) => {
                // The fit's family: what its generated coefficient file selects, plus the fit's own check.
                sel.math_coeffs(repo, f);
                sel.xtask_cmds.insert(format!("remez --check {f}"));
                sel.notes.push(format!("{f}: a fit file (the family's math suites, `cargo xtask remez --check {f}` and `cargo xtask tables --check`, not FULL)"));
            }
            Some(Class::MathTables) => {
                // The generator is a niji-mathtools source like any other (its own mapping), and it writes every
                // coefficient family: the whole math set and both checks.
                ordinary_mapping(repo, f, &mut sel);
                sel.math_coeffs(repo, f);
                sel.xtask_cmds.insert("kernel-index --check".to_string());
                sel.notes.push(format!("{f}: the tables generator (its own mapping, every math suite, `cargo xtask tables --check` and `kernel-index --check`, not FULL)"));
            }
            Some(Class::MathToolFeed(feeds)) => {
                // A generator input: its own mapping (niji-mathtools' unit tests) and the checks that prove the
                // generated files still follow from it. The checks pass only when the output is unchanged, so the
                // math suites are not selected here (a changed output is a changed coefficient file, its own row).
                ordinary_mapping(repo, f, &mut sel);
                let mut what = Vec::new();
                if feeds.remez {
                    if repo.fits.is_empty() {
                        sel.full.push(format!("{f}: feeds `cargo xtask remez`, but the tree has no fit file to check"));
                    } else {
                        let fits: Vec<&str> = repo.fits.iter().map(String::as_str).collect();
                        sel.xtask_cmds.insert(format!("remez --check {}", fits.join(" ")));
                        what.push("`cargo xtask remez --check` (every fit)");
                    }
                }
                if feeds.tables {
                    sel.xtask_cmds.insert("tables --check".to_string());
                    sel.xtask_cmds.insert("kernel-index --check".to_string());
                    what.push("`cargo xtask tables --check` and `kernel-index --check`");
                }
                sel.notes.push(format!("{f}: a generator input (its own mapping, {}, not FULL)", what.join(", ")));
            }
            None => ordinary_mapping(repo, f, &mut sel),
        }
    }
    sel
}

/// The mapping of a source file that no rule above claims: its path class and the unit tests of the crate that owns
/// it (AFF-OWNER). One helper for the unclaimed files and the tables generator (XTASK-AFFECTED-MATH-3), so the
/// generator's selection cannot drift from what any other niji-mathtools source selects.
fn ordinary_mapping(repo: &Repo, f: &str, sel: &mut Selection) {
    classify_path(repo, f, sel);
    sel.own_suite(repo, f);
}

/// GATE-DEV-NO-FULL (owner, 11-19: developers gate what their change affects, the CI train runs the FULL gate on the
/// merged tree): the class of a changed file whose rule escalated, which picks the bounded set a per-fix tier runs in
/// FULL's place ([`Selection::hand_to_train`]). Every class also gets `cargo xtask static` and every cheap FULL step
/// ([`prechecks`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrainClass {
    /// xtask code: the xtask unit tests, the xtask clippy and the command(s) the module implements ([`XTASK_TRAIN`]).
    Xtask,
    /// What the products link at the bottom (csys, `crates/abi`, the product crates, linker inputs, `scripts/`): the
    /// products build with the start-up layout tests on it, `k5`, the owning crate's own mapping and unit tests and the
    /// unit tests of the crates that depend on it directly (one hop).
    Image,
    /// A generated table, generated source or generator input: the generator checks (cheap steps) and the code that
    /// reads the file (`readers_of`), plus the owning crate's mapping for a Rust source.
    Generated,
    /// Build configuration: clippy, and the changed crate's unit and test targets.
    Config,
    /// A path no rule knows: as build configuration.
    Unknown,
}

impl TrainClass {
    fn of(f: &str) -> TrainClass {
        let file = f.rsplit('/').next().unwrap_or(f);
        if f.starts_with("xtask/") {
            TrainClass::Xtask
        } else if f.starts_with("csys/") || f.starts_with("crates/abi/") || f.starts_with("crates/libc-so/") || f.starts_with("crates/libm-so/") || f.starts_with("crates/native/link/") || crate_linker_input(f) || f.starts_with("scripts/") {
            TrainClass::Image
        } else if matches!(f, "spec/clauses.tsv" | "spec/symbols.tsv" | "spec/primitives.tsv") || ["spec/abi/", "spec/unicode/", "include/", "libc-include/", "headers/", "crates/math/fits/", "crates/math/src/coeffs/"].iter().any(|p| f.starts_with(p)) || file.ends_with("_gen.rs") || file == "tables.rs" || file == "builtin_items.rs" || (f.starts_with("crates/") && f.contains("/src/") && !f.ends_with(".rs")) {
            TrainClass::Generated
        } else if build_config(f) {
            TrainClass::Config
        } else {
            TrainClass::Unknown
        }
    }
}

/// GATE-DEV-NO-FULL: an xtask module's own command(s) (`cargo xtask <c>`), its generator checks (precheck names, run
/// first) and whether it shapes the start-up image (the start-up layout tests on fresh products). A module not listed
/// gets the xtask unit tests, clippy and `cargo xtask static` (which runs every source check) only.
const XTASK_TRAIN: &[(&str, &[&str], &[&str], bool)] = &[
    ("so", &[LAYOUT_CHECK], &[], true),
    ("hottext", &[LAYOUT_CHECK], &[], true),
    ("coldbss", &[LAYOUT_CHECK], &[], true),
    ("layout", &[LAYOUT_CHECK], &[], true),
    ("layout_verdict", &[LAYOUT_CHECK], &[], true),
    ("startup_ro", &[LAYOUT_CHECK], &[], true),
    ("native_examples", &["native"], &[], false),
    ("rust_dylib", &["rust-dylib"], &[], false),
    ("spec", &[], &["stubs", "trace"], false),
    ("csys", &[], &["csys-gen-check"], false),
    ("abi", &[], &["abi-gen-check", "headers-gen-check"], false),
    ("headers", &[], &["headers-gen-check"], false),
    ("unicode", &[], &["unicode-gen-check"], false),
    ("encodings", &[], &["encodings-gen-check"], false),
    ("charmaps", &[], &["encodings-gen-check", "locale-gen-check"], false),
    ("langinfo", &[], &["locale-gen-check"], false),
    ("native", &[], &["native-gen-check"], false),
    ("compat", &[], &["compat-gen-check"], false),
    ("math", &[], &["math-gen-check", "remez-check", "tables-check"], false),
    ("fuzz", &[], &["fuzz-check"], false),
];

impl Selection {
    /// XTASK-RECORD-READERS: the narrowed xtask tests run (record readers selected, the whole suite not).
    pub fn xtask_narrowed(&self) -> bool {
        !self.xtask_tests && (!self.xtask_readers.units.is_empty() || !self.xtask_readers.itests.is_empty())
    }

    /// Tests: no rule escalated (neither FULL nor, in a per-fix tier, the train's).
    #[cfg(test)]
    fn no_escalation(&self) -> bool {
        self.full.is_empty() && self.train.is_empty()
    }

    /// GATE-DEV-NO-FULL: move every escalation to [`Selection::train`] and select, per changed file it names, the
    /// bounded set of the file's [`TrainClass`]. A bounded mapping that escalates again (the own mapping of a generated
    /// source) adds a train line, never FULL.
    fn hand_to_train(&mut self, repo: &Repo, files: &[String]) {
        let reasons = std::mem::take(&mut self.full);
        let mut done = BTreeSet::new();
        for r in &reasons {
            // The changed file a reason names: the longest changed path it starts with (`<file>: <why>`).
            let f = files.iter().filter(|f| r.starts_with(&format!("{f}: "))).max_by_key(|f| f.len()).map_or("", String::as_str);
            if done.insert(f.to_string()) {
                self.bounded(repo, f);
            }
        }
        self.train = reasons;
        self.train.append(&mut self.full);
        self.train.dedup();
    }

    /// The bounded set of changed file `f` (`""`: a reason that names no changed file, as an unknown path).
    fn bounded(&mut self, repo: &Repo, f: &str) {
        let class = if f.is_empty() { TrainClass::Unknown } else { TrainClass::of(f) };
        let why = format!("{f}: bounded set ({class:?}); FULL is the train's");
        self.xtask_cmds.insert("static".to_string());
        let mut what: Vec<String> = Vec::new();
        match class {
            TrainClass::Xtask => {
                self.xtask_tests = true;
                add(&mut self.clippy, "xtask".to_string(), &why);
                what.push("the xtask unit tests, clippy".into());
                if let Some((_, cmds, checks, startup)) = xtask_module(f).and_then(|m| XTASK_TRAIN.iter().find(|(t, ..)| *t == m)) {
                    for c in *cmds {
                        self.xtask_cmds.insert(c.to_string());
                        self.example_steps |= matches!(*c, "native" | "rust-dylib");
                        what.push(format!("`cargo xtask {c}`"));
                    }
                    for c in *checks {
                        self.gen_prechecks.insert(c.to_string());
                    }
                    if *startup {
                        self.layout_tests(repo, f);
                        what.push("the start-up layout tests".into());
                    }
                }
            }
            TrainClass::Image => {
                self.k5 = true;
                self.layout_tests(repo, f);
                what.push("the products build with the start-up layout tests, k5".into());
                if f.ends_with(".rs") && repo.crate_of(f).is_some() {
                    ordinary_mapping(repo, f, self);
                }
                let owner = if f.starts_with("csys/") { Some(CSYS_CRATE.to_string()) } else { repo.crate_of(f).map(|c| c.name.clone()) };
                // AFFECTED-LAYOUT-ROWS: in the direct tier, an entries-only change of an entry table reaches the
                // dependents only through the modules naming a changed entry (their crates' unit tests come from the
                // mapping above), and a file of the crate's `tests/` is compiled into its own targets only.
                let alone = self.direct && (repo.entry_change(f).is_some() || repo.crate_of(f).is_some_and(|c| f[c.dir.len() + 1..].starts_with("tests/")));
                if let Some(o) = owner {
                    add(&mut self.clippy, o.clone(), &why);
                    add(&mut self.libs, o.clone(), &why);
                    let hop: Vec<String> = if alone { Vec::new() } else { repo.crates.iter().filter(|c| c.deps.contains(&o)).map(|c| c.name.clone()).collect() };
                    for d in &hop {
                        add(&mut self.libs, d.clone(), &format!("{why} (depends on `{o}`)"));
                    }
                    what.push(format!("the unit tests of `{o}` and its one-hop dependents ({})", if hop.is_empty() { "none".to_string() } else { hop.join(", ") }));
                }
            }
            TrainClass::Generated => {
                what.push("the generator checks".into());
                if f.ends_with(".rs") && repo.crate_of(f).is_some() {
                    ordinary_mapping(repo, f, self);
                    what.push("the file's own mapping".into());
                } else if let Some(c) = repo.crate_of(f) {
                    add(&mut self.clippy, c.name.clone(), &why);
                    add(&mut self.libs, c.name.clone(), &why);
                    what.push(format!("the unit tests of `{}`", c.name));
                }
            }
            TrainClass::Config | TrainClass::Unknown => {
                let c = repo.crate_of(f).map(|c| c.name.clone());
                add(&mut self.clippy, c.clone().unwrap_or_else(|| "workspace".to_string()), &why);
                what.push("clippy".into());
                if let Some(c) = c {
                    add(&mut self.libs, c.clone(), &why);
                    for t in repo.targets.iter().filter(|t| t.krate == c) {
                        add(&mut self.tests, (t.krate.clone(), t.name.clone()), &why);
                    }
                    what.push(format!("the tests of `{c}`"));
                }
            }
        }
        if !f.is_empty() {
            let readers = readers_of(repo, f, &format!("{f}: the code names the file"), self);
            if !readers.is_empty() {
                what.push(format!("its readers ({})", readers.join(", ")));
            }
        }
        self.notes.push(format!("{}: {class:?} bounded set: {}, `cargo xtask static`, every cheap FULL step (FULL: the train's)", if f.is_empty() { "(no changed file)" } else { f }, what.join(", ")));
    }
}

/// XTASK-AFFECTED-DOCS-PATHS (D-X.35): a documentation file (rule 2) selects no tests by itself, only the always-run
/// checks and `cargo xtask static` (lab names, decision and compat ids, the register, trace). A file that code names
/// as a path (`names_path`) selects what reads it: the test target, the owning crate's unit tests (a crate source),
/// or the xtask unit tests (an xtask source). Known limit: a path assembled at run time (`format!("docs/{x}")`) is
/// not seen; the readers found that way today are static checks, which run anyway.
fn docs_readers(repo: &Repo, f: &str, sel: &mut Selection) {
    sel.xtask_cmds.insert("static".to_string());
    let mut readers = path_readers(repo, f, sel);
    // XTASK-AFFECTED-TOOL-TESTS: an operator tool that a test reaches without naming it selects the readers of the
    // path the test does name.
    for (_, _, via, why) in TOOL_REACH.iter().filter(|(dir, ext, _, _)| tool_reached(f, dir, ext)) {
        readers.extend(readers_of(repo, &format!("tools/{via}"), &format!("{f}: reached through tools/{via} ({why})"), sel));
    }
    // WEBSITE-LIBNIJI-ORG (D-X.187): a file of the site's sources selects the site's own check (the whole build and
    // its link check), and no test: the generator's suite is reached by that command, not named by a test.
    if f.starts_with(WEBSITE_DIR) {
        sel.xtask_cmds.insert("website".to_string());
        readers.push("`cargo xtask website`".to_string());
    }
    readers.sort();
    readers.dedup();
    if readers.is_empty() {
        sel.notes.push(format!("{f}: docs only (stubs, policy checks, `cargo xtask static`; no tests)"));
    } else {
        sel.notes.push(format!("{f}: docs read by code (stubs, policy checks, `cargo xtask static`, and its readers: {})", readers.join(", ")));
    }
}

/// The code that names `f` as a path (`names_path`), selected: a test target, the owning crate's unit tests (a crate
/// source), the xtask unit tests (an xtask source). Returns the readers' names for the note.
///
/// XTASK-DOC-READERS (D-X.219): when only xtask code names `f` (no test target, no crate source), the xtask tests
/// that read it ([`file_readers`], a scan at selection time) instead of the whole xtask suite; a scan that finds no
/// test keeps the whole suite. A file another rule gives the whole suite to (`xtask_tests`) still gets it, and the
/// FULL train runs it.
fn path_readers(repo: &Repo, f: &str, sel: &mut Selection) -> Vec<String> {
    let crate_reads = repo.targets.iter().any(|t| names_path(&t.text, f)) || repo.nodes.iter().any(|n| names_path(&n.text, f));
    let named: Vec<&str> = repo.xtask_texts.iter().filter(|(_, t)| names_path(t, f)).map(|(p, _)| p.as_str()).collect();
    if !crate_reads && !named.is_empty() {
        let r = file_readers(&repo.xtask_texts, f);
        if !r.units.is_empty() || !r.itests.is_empty() {
            let note = format!("the xtask tests that read it ({} unit-test filters, {} integration targets; named in {}), not the whole xtask suite", r.units.len(), r.itests.len(), named.join(", "));
            sel.xtask_readers.merge(r);
            return vec![note];
        }
    }
    readers_of(repo, f, &format!("{f}: the source names the file"), sel)
}

/// WEBSITE-LIBNIJI-ORG (D-X.187): the libniji.org site's sources. A change under it is docs (`docs_readers`) and
/// selects `cargo xtask website`.
const WEBSITE_DIR: &str = "website/";

/// XTASK-AFFECTED-TOOL-TESTS: operator tools under `tools/` (rule 2) that a test reaches at run time without naming
/// the file, so `names_path` cannot see them: `(directory or file, extension, the path the test names, why)`, the
/// paths relative to `tools/` (written in full, this module's own text would name them and read as their reader). A
/// changed file under the directory (direct children only) with that extension (`""`: any), or the file itself,
/// selects the readers of the named path. The tools a test names directly (`tools/probe/probe` in
/// `xtask/tests/probe_client.rs`, the `tools/deb` steps, `tools/hottext/runner.sh`, ...) need no row.
const TOOL_REACH: [(&str, &str, &str, &str); 6] = [
    ("sandbox/profiles/", "", "sandbox/seccomp_run.c", "the sandbox tier hands each profile and its expected calls to the launcher"),
    ("hottext/", ".sh", "hottext", "a test lists the directory and reads every script; runner.sh's test runs canon_host.sh"),
    ("deb/copyright", "", "deb/system.sh", "system.sh stages it in the symbols-only run"),
    ("deb/system/", "", "deb/system.sh", "system.sh stages its configuration files in the symbols-only run"),
    // AFFECTED-PACKAGING-LD: the packages' `libc.so`/`libm.so` linker scripts (manifest.tsv text rows) are packaging
    // data, not a link input of the products.
    ("deb/coexist/", "", "deb/check.sh", "manifest.py lint requires each text row's file; build.sh installs it in niji6-dev and check.sh compares the package's copy"),
    ("deb/system/", ".ld", "deb/check-system.sh", "manifest.py lint requires each text row's file; check-system.sh compares libc6-dev's copy"),
];

/// Whether changed file `f` is reached through a `TOOL_REACH` row `(dir, ext)`: `tools/<dir>` itself, or a direct
/// child of the directory `tools/<dir>` (`dir` ending in `/`) whose name ends in `ext`.
fn tool_reached(f: &str, dir: &str, ext: &str) -> bool {
    let Some(f) = f.strip_prefix("tools/") else { return false };
    f == dir || (dir.ends_with('/') && f.strip_prefix(dir).is_some_and(|rest| !rest.contains('/') && rest.ends_with(ext)))
}

/// The code that names `f` as a path, selected with the reason `why` (see `path_readers`). The xtask sources include
/// the xtask integration tests (`xtask/tests/`), which `cargo test -p xtask` runs with the unit tests.
fn readers_of(repo: &Repo, f: &str, why: &str, sel: &mut Selection) -> Vec<String> {
    let mut readers = Vec::new();
    for t in repo.targets.iter().filter(|t| names_path(&t.text, f)) {
        add(&mut sel.tests, (t.krate.clone(), t.name.clone()), why);
        readers.push(format!("{}::{}", t.krate, t.name));
    }
    for n in repo.nodes.iter().filter(|n| names_path(&n.text, f)) {
        add(&mut sel.libs, n.krate.clone(), why);
        readers.push(format!("lib:{}", n.krate));
    }
    if let Some((x, _)) = repo.xtask_texts.iter().find(|(_, t)| names_path(t, f)) {
        sel.xtask_tests = true;
        readers.push(format!("xtask ({x})"));
    }
    readers
}

/// Whether `text` names `path` as a path in code: on a line that is not a comment, right after a quote or a `/`
/// (`"spec/behaviour/x.txt"`, `"/../../spec/behaviour/x.txt"`, `root.join("docs/x.tsv")`). A path cited in a comment
/// or a doc comment is a reference for the reader, not a read. A top-level file (`README.md`) has no directory to tell
/// a path from a bare file name (`"README.md"` in a list of names to skip), so it needs a `/` before it or `join("`.
fn names_path(text: &str, path: &str) -> bool {
    let at = |pre: &str| pre.ends_with('/') || (pre.ends_with('"') && (path.contains('/') || pre.ends_with("join(\"")));
    text.lines().filter(|l| !matches!(l.trim_start().get(..2), Some("//" | "/*" | "* "))).any(|l| l.match_indices(path).any(|(i, _)| at(&l[..i])))
}

/// XTASK-RECORD-READERS (D-X.209): the xtask tests a change under `records/` can reach, found by a scan of the xtask
/// sources ([`Repo::xtask_texts`]: `xtask/src` without this file's own tests, and `xtask/tests`) at selection time,
/// never from a kept list, so a new reader is selected the day it is added.
///
/// What the scan reads (comment lines dropped): an ITEM is a `fn`, `const` or `static` starting a line indented at
/// most 4 spaces (top level, an `impl`, `mod tests`); its text runs to the next item. An item READS records when its
/// text names a records path ([`names_records`]), or names an item that reads: by its bare name in the same file, or,
/// from another file, by a name that file reaches as `<module>::<name>` (a call or a `use <module>::{..}`; `crate::`
/// for `main.rs`, `super::` from a child module). So a helper's callers count as readers, to any depth.
///
/// Selected: (1) the whole unit-test module (`<path>::`) of every source whose code names records directly (the
/// reader modules: records, compat_ids, trace, layout, ...; `register` only compares paths, so not); (2) every other unit test (`#[test]`) whose
/// text reads (directly or through a helper anywhere in xtask); (3) every integration-test target whose text names
/// records or a command whose `main.rs` arm (`"<cmd>" =>`) reads.
///
/// What it cannot see: a records path assembled at run time from strings that do not spell it, a read through a
/// trait object or a function pointer stored outside the reading item's text, a macro body, and a name reached only
/// through a glob `use <module>::*` from another file. `cargo xtask static`, which runs on every record change,
/// checks the real tree through every one of those, and the FULL train gate runs the whole suite.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct XtaskReaders {
    /// libtest name filters for `cargo test -p xtask --bins -- <filters>` -> why.
    pub units: BTreeMap<String, String>,
    /// Integration-test targets (`cargo test -p xtask --test <name>`) -> why.
    pub itests: BTreeMap<String, String>,
}

impl XtaskReaders {
    /// XTASK-DOC-READERS (D-X.219): add `other`'s tests (a union; a test selected twice keeps its first why).
    fn merge(&mut self, other: XtaskReaders) {
        for (k, why) in other.units {
            self.units.entry(k).or_insert(why);
        }
        for (k, why) in other.itests {
            self.itests.entry(k).or_insert(why);
        }
    }
}

/// The records directory's name, spelled so that this file's own scan code ([`names_records`]) does not read as a
/// reader of it.
const RECORDS_NAME: &str = concat!("rec", "ords");

/// Whether code `text` (comment lines are skipped) reads records: on one line, a records path (`"records/…"`, `/records/…`)
/// that is not the operand of a comparison (`starts_with(`, `strip_prefix(`, `contains(`, `==`, ...: a path
/// classifier, not a read), or the directory as a string (`"records"`) bound (`= "records"`), joined
/// (`join("records")`) or in a list (`[.., "records", ..]`); a tuple's label (`("records", "why")`) or a match arm
/// (`"records" =>`, a command name) is not a read.
fn names_records(text: &str) -> bool {
    const COMPARE: [&str; 10] = ["starts_with(", "strip_prefix(", "ends_with(", "strip_suffix(", "contains(", "find(", "==", "!=", "matches(", "trim_start_matches("];
    let path = format!("{RECORDS_NAME}/");
    let dir = format!("\"{RECORDS_NAME}\"");
    text.lines().filter(|l| !matches!(l.trim_start().get(..2), Some("//" | "/*" | "* "))).any(|l| {
        let path_read = l.match_indices(&path).any(|(i, _)| {
            let pre = &l[..i];
            pre.ends_with('/') || (pre.ends_with('\u{22}') && !COMPARE.iter().any(|c| pre[..pre.len() - 1].trim_end().ends_with(c)))
        });
        path_read
            || l.match_indices(&dir).any(|(i, _)| {
                let pre = l[..i].trim_end();
                let open = pre.chars().rev().scan(0i32, |depth, c| {
                    *depth += match c { ')' | ']' => 1, '(' | '[' => -1, _ => 0 };
                    Some((*depth, c))
                }).find(|&(d, _)| d < 0).map(|(_, c)| c);
                (pre.ends_with('=') && !pre.ends_with("==") && !pre.ends_with("!=")) || pre.ends_with("join(") || open == Some('[')
            })
    })
}

/// One item of [`record_readers`]'s scan.
struct ScanItem {
    name: String,
    test: bool,
    /// The inline module it sits in (`tests`), empty at the file's top level.
    inline: String,
    text: String,
    idents: HashSet<String>,
    /// Its text with string contents blanked ([`blank_strings`]).
    bare: String,
    /// The `(module, name)` pairs its text names ([`qualified_names`]).
    reach: HashSet<(String, String)>,
}

fn is_ident_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// Whether `text` uses the name `n` unqualified (a whole word not right after `::`): a call of the same file's item,
/// not `other::n`.
fn names_unqualified(text: &str, n: &str) -> bool {
    text.match_indices(n).any(|(i, _)| {
        let (pre, post) = (&text[..i], &text[i + n.len()..]);
        !pre.ends_with(is_ident_char) && !post.starts_with(is_ident_char) && !pre.ends_with("::")
    })
}

fn ident_set(s: &str) -> HashSet<String> {
    s.split(|c: char| !is_ident_char(c)).filter(|w| !w.is_empty()).map(String::from).collect()
}

/// The `(module, name)` pairs `code` reaches as `module::name` or `module::{a, b}`.
fn qualified_names(code: &str) -> HashSet<(String, String)> {
    let mut out = HashSet::new();
    for (i, _) in code.match_indices("::") {
        let before = &code[..i];
        let m = &before[before.trim_end_matches(is_ident_char).len()..];
        if m.is_empty() {
            continue;
        }
        let after = code[i + 2..].trim_start();
        if let Some(group) = after.strip_prefix('{') {
            out.extend(ident_set(group.split('}').next().unwrap_or_default()).into_iter().map(|n| (m.to_string(), n)));
        } else {
            let n: String = after.chars().take_while(|&c| is_ident_char(c)).collect();
            if !n.is_empty() {
                out.insert((m.to_string(), n));
            }
        }
    }
    out
}

/// The double quote as a byte: a quote byte literal reads as the start of a string to the unsafe audit's `strip`.
const QUOTE: u8 = 0x22;

/// `code` with the contents of its string and character literals (`"…"`, `r#"…"#`, `b"…"`, `'x'`) blanked to spaces,
/// newlines kept, so byte offsets agree: a name or a `fn` inside a string (a test's source fixture) is not code.
fn blank_strings(code: &str) -> String {
    let b = code.as_bytes();
    let mut out = b.to_vec();
    let mut i = 0;
    let blank = |out: &mut Vec<u8>, from: usize, to: usize| out[from..to].iter_mut().filter(|c| **c != b'\n').for_each(|c| *c = b' ');
    while i < b.len() {
        let raw = (b[i] == b'r' || (b[i] == b'b' && b.get(i + 1) == Some(&b'r'))) && (i == 0 || !is_ident_char(b[i - 1] as char));
        if raw {
            let at = i + if b[i] == b'b' { 2 } else { 1 };
            let hashes = b[at..].iter().take_while(|&&c| c == b'#').count();
            if b.get(at + hashes) == Some(&QUOTE) {
                let close: Vec<u8> = std::iter::once(QUOTE).chain(std::iter::repeat_n(b'#', hashes)).collect();
                let start = at + hashes + 1;
                let end = b[start..].windows(close.len()).position(|w| w == close.as_slice()).map_or(b.len(), |p| start + p);
                blank(&mut out, start, end);
                i = end + close.len();
                continue;
            }
        }
        match b[i] {
            QUOTE => {
                let mut j = i + 1;
                while j < b.len() && b[j] != QUOTE {
                    j += if b[j] == b'\\' { 2 } else { 1 };
                }
                let j = j.min(b.len());
                blank(&mut out, i + 1, j);
                i = j + 1;
            }
            b'\'' if b.get(i + 2) == Some(&b'\'') && b[i + 1] != b'\\' => i += 3,
            b'\'' if b.get(i + 1) == Some(&b'\\') => {
                let end = b[i + 2..].iter().position(|&c| c == b'\'').map_or(b.len(), |p| i + 2 + p);
                blank(&mut out, i + 1, end);
                i = end + 1;
            }
            _ => i += 1,
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| code.to_string())
}

/// The items of `code` (comment lines already dropped), see [`record_readers`].
fn scan_items(code: &str) -> Vec<ScanItem> {
    let ident = |s: &str| -> String { s.chars().take_while(|&c| is_ident_char(c)).collect() };
    let mut starts: Vec<(usize, String, bool, String)> = Vec::new();
    let (mut inline, mut test, mut off) = (String::new(), false, 0);
    let blank = blank_strings(code);
    for line in blank.split_inclusive('\n') {
        let t = line.trim();
        if line.len() - line.trim_start_matches(' ').len() <= 4 && !t.is_empty() {
            if t.starts_with("#[") {
                test |= t.starts_with("#[test]");
            } else {
                let mut r = t;
                if let Some(v) = r.strip_prefix("pub") {
                    r = if v.starts_with('(') { v.split_once(") ").map_or("", |x| x.1) } else { v.trim_start() };
                }
                let r = r.trim_start_matches("async ").trim_start_matches("unsafe ").trim_start_matches("const fn ");
                if let Some(m) = r.strip_prefix("mod ") {
                    inline = ident(m);
                } else if t == "}" && line.starts_with('}') {
                    inline.clear();
                }
                let name = if t.starts_with("const fn ") || t.contains(" const fn ") { Some(ident(r)) } else { r.strip_prefix("fn ").or_else(|| r.strip_prefix("const ")).or_else(|| r.strip_prefix("static ").map(|s| s.trim_start_matches("mut "))).map(ident) };
                if let Some(n) = name.filter(|n| !n.is_empty()) {
                    starts.push((off, n, test, inline.clone()));
                }
                test = false;
            }
        }
        off += line.len();
    }
    let ends: Vec<usize> = starts.iter().skip(1).map(|s| s.0).chain(std::iter::once(code.len())).collect();
    starts
        .into_iter()
        .zip(ends)
        .map(|((at, name, test, inline), end)| {
            let (text, bare) = (code[at..end].to_string(), &blank[at..end]);
            ScanItem { name, test, inline, idents: ident_set(bare), reach: qualified_names(bare), bare: bare.to_string(), text }
        })
        .collect()
}

/// XTASK-RECORD-READERS: the scan (see [`XtaskReaders`]) over `texts`, `(path from the root, text)` of the xtask
/// sources.
pub(crate) fn record_readers(texts: &[(String, String)]) -> XtaskReaders {
    reader_scan(texts, &names_records, "records/")
}

/// XTASK-DOC-READERS (D-X.219): the same scan for one file `path` (a doc or data file only xtask code names): an item
/// reads it when its code names the path ([`names_path`]), so the reader modules, the tests that reach a reader through
/// a helper and the integration targets that name the path or run a reading command are selected, as for records/.
pub(crate) fn file_readers(texts: &[(String, String)], path: &str) -> XtaskReaders {
    reader_scan(texts, &|t: &str| names_path(t, path), path)
}

/// The scan of [`XtaskReaders`] over `texts`: `read_by(code)` says whether code names what is read (`what`, for the
/// notes).
fn reader_scan(texts: &[(String, String)], read_by: &dyn Fn(&str) -> bool, what: &str) -> XtaskReaders {
    struct File {
        rel: String,
        /// Module path under `xtask/src` (`records`, `check`), `None` for an integration-test file.
        segs: Option<Vec<String>>,
        code: String,
        /// The `(module, name)` pairs its `use` lines import.
        uses: HashSet<(String, String)>,
        items: Vec<ScanItem>,
    }
    let files: Vec<File> = texts
        .iter()
        .map(|(rel, text)| {
            let code: String = text.lines().filter(|l| !matches!(l.trim_start().get(..2), Some("//" | "/*" | "* "))).map(|l| format!("{l}\n")).collect();
            let segs = rel.strip_prefix("xtask/src/").and_then(|p| p.strip_suffix(".rs")).map(|p| {
                let mut s: Vec<String> = p.split('/').map(String::from).collect();
                if s.last().is_some_and(|l| ["main", "lib", "mod"].contains(&l.as_str())) {
                    s.pop();
                }
                s
            });
            let uses = qualified_names(&blank_strings(&code).lines().filter(|l| l.trim_start().starts_with("use ") || l.trim_start().starts_with("pub use ")).collect::<Vec<_>>().join("\n"));
            File { rel: rel.clone(), segs, uses, items: scan_items(&code), code }
        })
        .collect();
    // How file `f` names an item of file `g`: `<last segment>::`, `crate::` (main.rs), `super::` (a child module).
    let reaches = |f: &File, item: &ScanItem, g: &File, n: &str| -> bool {
        let Some(gs) = &g.segs else { return false };
        let pair = |m: &str| { let p = (m.to_string(), n.to_string()); item.reach.contains(&p) || f.uses.contains(&p) };
        pair(gs.last().map_or("crate", String::as_str)) || f.segs.as_ref().is_some_and(|fs| fs.len() == gs.len() + 1 && fs.starts_with(gs) && pair("super"))
    };
    let mut via: Vec<Vec<Option<String>>> = files.iter().map(|f| f.items.iter().map(|i| read_by(&i.text).then(|| format!("names {what}"))).collect()).collect();
    loop {
        let mut readers: Vec<(usize, &str)> = Vec::new();
        for (g, f) in files.iter().enumerate() {
            readers.extend(f.items.iter().zip(&via[g]).filter(|(i, v)| !i.test && v.is_some()).map(|(i, _)| (g, i.name.as_str())));
        }
        let mut changed = false;
        for (k, f) in files.iter().enumerate() {
            for (j, item) in f.items.iter().enumerate() {
                if via[k][j].is_some() {
                    continue;
                }
                if let Some((g, n)) = readers.iter().find(|&&(g, n)| item.idents.contains(n) && ((g == k && names_unqualified(&item.bare, n)) || reaches(f, item, &files[g], n))) {
                    via[k][j] = Some(format!("through {}", if *g == k { n.to_string() } else { format!("{}::{n}", files[*g].segs.as_ref().map_or("crate".to_string(), |s| if s.is_empty() { "crate".to_string() } else { s.join("::") })) }));
                    changed = true;
                }
            }
        }
        if !changed {
            break;
        }
    }
    let mut out = XtaskReaders::default();
    for (k, f) in files.iter().enumerate() {
        let Some(segs) = &f.segs else { continue };
        if !segs.is_empty() && read_by(&f.code) {
            out.units.insert(format!("{}::", segs.join("::")), format!("{}: a reader module (its code names {what}; its unit tests)", f.rel));
            continue;
        }
        for (j, item) in f.items.iter().enumerate().filter(|(_, i)| i.test) {
            if let Some(how) = &via[k][j] {
                let path: Vec<&str> = segs.iter().map(String::as_str).chain([item.inline.as_str(), item.name.as_str()]).filter(|s| !s.is_empty()).collect();
                out.units.insert(path.join("::"), format!("{}: test {} reads {what} ({how})", f.rel, item.name));
            }
        }
    }
    // The `main.rs` commands whose arm reads: `"<cmd>" =>` (or `"<cmd>" if ... =>`) to the next arm.
    let mut commands = BTreeSet::new();
    if let Some((m, main)) = files.iter().enumerate().find(|(_, f)| f.rel == "xtask/src/main.rs") {
        let lines: Vec<&str> = main.code.lines().collect();
        let arm = |l: &str| l.trim_start().strip_prefix('\u{22}').and_then(|r| r.split_once('\u{22}')).filter(|(c, rest)| !c.is_empty() && (rest.trim_start().starts_with("=>") || rest.trim_start().starts_with("if ") || rest.trim_start().starts_with('|'))).map(|(c, _)| c.to_string());
        let arms: Vec<usize> = (0..lines.len()).filter(|&i| arm(lines[i]).is_some()).collect();
        for (a, &i) in arms.iter().enumerate() {
            let text = lines[i..arms.get(a + 1).copied().unwrap_or(lines.len()).min(i + 12)].join("\n");
            let (ids, reach) = (ident_set(&text), qualified_names(&text));
            let reads = files.iter().enumerate().any(|(g, f)| f.items.iter().enumerate().any(|(j, it)| !it.test && via[g][j].is_some() && ids.contains(&it.name) && ((g == m && names_unqualified(&text, &it.name)) || f.segs.as_ref().is_some_and(|s| reach.contains(&(s.last().cloned().unwrap_or_else(|| "crate".into()), it.name.clone()))))));
            if reads || read_by(&text) {
                commands.extend(arm(lines[i]));
            }
        }
    }
    let target = |rel: &str| -> Option<String> {
        let rest = rel.strip_prefix("xtask/tests/")?;
        match rest.split_once('/') {
            None => rest.strip_suffix(".rs").map(String::from),
            Some((dir, _)) => texts.iter().any(|(p, _)| *p == format!("xtask/tests/{dir}/main.rs")).then(|| dir.to_string()),
        }
    };
    for f in files.iter().filter(|f| f.segs.is_none()) {
        let Some(t) = target(&f.rel) else { continue };
        let cmd = commands.iter().find(|c| f.code.contains(&format!("\"{c}\"")));
        if read_by(&f.code) || cmd.is_some() {
            let how = cmd.map_or(format!("names {what}"), |c| format!("runs `cargo xtask {c}`, which reads {what}"));
            out.itests.entry(t).or_insert_with(|| format!("{}: {how}", f.rel));
        }
    }
    out
}

/// `--only a,b,...`: the named binaries for a red/green run, NOT a gate. A name is a test
/// target (`name`, or `crate::name` when two crates have one), `conformance:<program>`,
/// `lib:<crate>` (its unit tests) or `xtask` (the xtask unit tests). An unknown or ambiguous
/// name is an error, never a guess.
pub fn select_only(repo: &Repo, list: &str) -> Result<Selection, String> {
    let mut sel = Selection { only: true, ..Selection::default() };
    for n in list.split(',').map(str::trim).filter(|n| !n.is_empty()) {
        if let Some(p) = n.strip_prefix("conformance:") {
            repo.conf.iter().find(|c| c.name == p).ok_or(format!("--only: no conformance program `{p}`"))?;
            add(&mut sel.conf, p.to_string(), "named (--only)");
        } else if let Some(c) = n.strip_prefix("lib:") {
            repo.crates.iter().find(|x| x.name == c).ok_or(format!("--only: no crate `{c}`"))?;
            add(&mut sel.libs, c.to_string(), "named (--only)");
        } else if n == "xtask" {
            sel.xtask_tests = true;
        } else {
            let (krate, name) = n.split_once("::").map_or((None, n), |(c, t)| (Some(c), t));
            let hits: Vec<&Target> = repo.targets.iter().filter(|t| t.name == name && krate.is_none_or(|c| t.krate == c)).collect();
            match hits.as_slice() {
                [t] => add(&mut sel.tests, (t.krate.clone(), t.name.clone()), "named (--only)"),
                [] => return Err(format!("--only: no test target `{n}`")),
                _ => return Err(format!("--only: `{n}` is a target of several crates ({}); name it as crate::target", hits.iter().map(|t| t.krate.as_str()).collect::<Vec<_>>().join(", "))),
            }
        }
    }
    if sel.tests.is_empty() && sel.conf.is_empty() && sel.libs.is_empty() && !sel.xtask_tests {
        return Err("--only: nothing named".into());
    }
    Ok(sel)
}

fn classify_path(repo: &Repo, f: &str, sel: &mut Selection) {
    // A dynamic-link helper source or a file its HELPER-FLAGS name (a version script): the programs
    // that use it are found by directive, not by name (every conformance program is the safe
    // selection).
    if f.starts_with("conformance/c/helpers/") {
        sel.all_conf(repo, &format!("{f}: a dynamic-link helper file (every conformance program)"));
        return;
    }
    if let Some(name) = f.strip_prefix("conformance/c/") {
        let stem = name.strip_suffix(".c").unwrap_or(name);
        if f.ends_with(".c") {
            add(&mut sel.conf, stem.to_string(), &format!("{f} changed"));
            for t in repo.targets.iter().filter(|t| t.text.contains(stem)) {
                add(&mut sel.tests, (t.krate.clone(), t.name.clone()), &format!("{f}: the test names the program"));
            }
        } else if f.ends_with(".h") && !name.contains('/') {
            // A shared header: the programs that include it (none found: every program).
            let users: Vec<&Conf> = repo.conf.iter().filter(|c| c.includes.contains(name)).collect();
            if users.is_empty() {
                sel.all_conf(repo, &format!("{f}: a header no program includes by name (every conformance program)"));
            }
            for c in users {
                add(&mut sel.conf, c.name.clone(), &format!("{f}: the program includes it"));
            }
            for t in repo.targets.iter().filter(|t| t.text.contains(name)) {
                add(&mut sel.tests, (t.krate.clone(), t.name.clone()), &format!("{f}: the test names the header"));
            }
        } else {
            sel.full.push(format!("{f}: unknown conformance file"));
        }
        return;
    }
    if f.starts_with("csys/src/") {
        return csys_map(repo, f, sel);
    }
    let Some(c) = repo.crate_of(f) else {
        sel.full.push(format!("{f}: not a path the selection knows (run everything)"));
        return;
    };
    let (cname, rest) = (c.name.clone(), &f[c.dir.len() + 1..]);
    if let Some(inner) = rest.strip_prefix("src/") {
        if !inner.ends_with(".rs") {
            sel.full.push(format!("{f}: non-Rust file under src (a generator input or data table)"));
            return;
        }
        let parts: Vec<&str> = inner.split('/').collect();
        let name = if cname == "niji-boundary" && parts.len() >= 2 && parts[0] == "posix" {
            parts[1].trim_end_matches(".rs").to_string()
        } else {
            parts[0].trim_end_matches(".rs").to_string()
        };
        let root = parts.len() == 1 && (name == "lib" || name == "main");
        if sel.direct && !root {
            match repo.entry_change(f) {
                Some(entries) => sel.narrow_entries(repo, &cname, &name, f, &entries),
                None => sel.narrow_direct(repo, &cname, &name, f),
            }
        } else if !NARROW.contains(&cname.as_str()) || root {
            let why = if root { format!("{f}: crate root file (wide)") } else { format!("{f}: `{cname}` is shared infrastructure (wide)") };
            sel.wide(repo, &cname, &why);
        } else {
            sel.narrow(repo, &cname, &name, f);
        }
        if repo.image.ldso.contains(&(cname.clone(), name.clone())) {
            for t in repo.targets.iter().filter(|t| t.krate == LDSO_TEST_CRATE && t.products) {
                add(&mut sel.tests, (t.krate.clone(), t.name.clone()), &format!("{f}: compiled only into ld.so, which the test runs from the products"));
            }
        }
        return;
    }
    if let Some(inner) = rest.strip_prefix("tests/") {
        add(&mut sel.clippy, cname.clone(), &format!("{f} changed"));
        let parts: Vec<&str> = inner.split('/').collect();
        // PRODUCTS-AREA-BINARIES: a module file of an area binary is its own test set; the area's `main.rs` is all of them.
        let area = (cname == crate::products_area::PACKAGE && parts.len() == 2).then_some(parts[0]);
        let own = match area {
            Some(a) if parts[1] == "main.rs" => a,
            Some(_) => parts[1].trim_end_matches(".rs"),
            None if parts.len() == 1 => parts[0].trim_end_matches(".rs"),
            None => parts[0],
        };
        let users = support_users(repo, &cname, &parts, f);
        let namers = support_namers(repo, &c.dir, &cname, &parts, f).or_else(|| users.clone());
        let mut found = false;
        for t in repo.targets.iter().filter(|t| t.krate == cname) {
            if t.name == own {
                add(&mut sel.tests, (cname.clone(), t.name.clone()), &format!("{f} changed"));
                found = true;
            }
            if parts.get(1) == Some(&"main.rs") && area.is_some_and(|a| crate::products_area::area_of(&t.name) == Some(a)) {
                add(&mut sel.tests, (cname.clone(), t.name.clone()), &format!("{f}: the area binary's root declares the module"));
                found = true;
            }
            if parts.len() > 1 && t.support.contains(parts[0]) {
                if let Some(n) = &namers {
                    if n.contains(&t.name) && users.is_some() {
                        let how = if t.uses.is_some() { "compiles the file (through `#[path]`, `mod` or `include!`)" } else { "names the directory and its includes cannot be followed" };
                        add(&mut sel.tests, (cname.clone(), t.name.clone()), &format!("{f}: the test {how}"));
                    } else if n.contains(&t.name) {
                        add(&mut sel.tests, (cname.clone(), t.name.clone()), &format!("{f}: the test names the file (or a file of `{}` that names it)", parts[0]));
                    }
                } else {
                    add(&mut sel.tests, (cname.clone(), t.name.clone()), &format!("{f}: the test names the directory `{}`", parts[0]));
                }
                found = true;
            }
            // Another target that includes the file (`#[path = "x.rs"] mod`, `include!`, `include_str!`).
            if parts.len() == 1 && t.name != own && t.text.lines().any(|l| l.contains(parts[0]) && ["#[path", "include!(", "include_str!(", "include_bytes!("].iter().any(|k| l.contains(k))) {
                add(&mut sel.tests, (cname.clone(), t.name.clone()), &format!("{f}: the test names the file"));
            }
        }
        // AFFECTED-SELECTION-FOLLOWUPS: a target of another crate that includes the file by a path through this crate's
        // directory (`#[path = "../../core/tests/support/verdict.rs"]` in niji-math's tests).
        let through = format!("{}/{rest}", c.dir.rsplit('/').next().unwrap_or(&c.dir));
        for t in repo.targets.iter().filter(|t| t.krate != cname) {
            if t.text.lines().any(|l| l.contains(&through) && ["#[path", "include!(", "include_str!(", "include_bytes!("].iter().any(|k| l.contains(k))) {
                add(&mut sel.tests, (t.krate.clone(), t.name.clone()), &format!("{f}: the test of `{}` includes the file by path", t.krate));
            } else if !f.ends_with(".rs") && names_path(&t.text[..t.own], f) {
                // PRODUCTS-AREA-BINARIES: an oracle program or script another crate's test runs by its path
                // (`build_pair("crates/core/tests/oracle/getopt_diff.c")` in niji-products).
                add(&mut sel.tests, (t.krate.clone(), t.name.clone()), &format!("{f}: the test of `{}` names the file by its path", t.krate));
            }
        }
        if !found {
            // A deleted or unknown test file: its crate's whole test set.
            for t in repo.targets.iter().filter(|t| t.krate == cname) {
                add(&mut sel.tests, (cname.clone(), t.name.clone()), &format!("{f}: cannot place the file (all tests of the crate)"));
            }
        }
        return;
    }
    if rest.starts_with("examples/") || rest.starts_with("benches/") || rest.ends_with(".md") {
        add(&mut sel.clippy, cname.clone(), &format!("{f} changed"));
        if rest.starts_with("examples/") {
            match example_steps(repo, &c.dir, f) {
                Err(why) => sel.full.push(format!("{f}: {why}")),
                Ok(steps) => {
                    for (cmd, why) in steps {
                        sel.example_steps = true;
                        sel.xtask_cmds.insert(cmd.clone());
                        sel.notes.push(format!("{f}: {why} (`cargo xtask {cmd}` on fresh products)"));
                    }
                }
            }
        }
        return;
    }
    sel.full.push(format!("{f}: unknown file of crate `{cname}`"));
}

/// XTASK-AFFECTED-EXAMPLES: the gate steps that build and run the crate example a changed file `f` under
/// `<dir>/examples/` belongs to, read from what uses the file rather than from a list:
/// 1. the examples: `examples/<n>.rs` itself; for a file of a module directory `examples/<d>/`, every example that
///    declares `mod <d>;`; for another top-level file, every example that names it;
/// 2. the xtask sources (this command's own excepted) that name such an example: `"<n>"` (`cargo rustc --example
///    <n>`) or its path `examples/<n>.rs`;
/// 3. for each, the step `cargo xtask test` runs from that module (`t.time("<step>", || <module>::<fn>(...))` in
///    `xtask/src/main.rs`) and the command arm that runs the same function alone (`"<cmd>" => <module>::<fn>(`).
///
/// Returns (command, why) per step. Empty: no gate step uses the file (`cargo xtask bench` builds the bench examples
/// off the gate), and its crate's clippy covers it. `Err` (FULL): the file belongs to no example, or a gate step uses
/// it with no command that runs that step alone.
fn example_steps(repo: &Repo, dir: &str, f: &str) -> Result<BTreeMap<String, String>, String> {
    let top = format!("{dir}/examples/");
    let rest = f.strip_prefix(&top).ok_or_else(|| format!("not under `{top}`"))?;
    let stem = |p: &str| p.rsplit('/').next().unwrap_or(p).trim_end_matches(".rs").to_string();
    let examples: Vec<String> = match rest.split_once('/') {
        None if rest.ends_with(".rs") => vec![stem(rest)],
        found => {
            let names = |t: &str| match found {
                Some((d, _)) => t.lines().map(str::trim).any(|l| l == format!("mod {d};") || l == format!("pub mod {d};")),
                None => t.contains(rest),
            };
            let users: Vec<String> = repo.examples.iter().filter(|(p, t)| p.starts_with(&top) && names(t)).map(|(p, _)| stem(p)).collect();
            if users.is_empty() {
                return Err(format!("no example of `{dir}` uses the file (cannot place it)"));
            }
            users
        }
    };
    let main = repo.xtask_texts.iter().find(|(p, _)| p == "xtask/src/main.rs").map_or("", |(_, t)| t.as_str());
    let mut steps = BTreeMap::new();
    for (p, text) in repo.xtask_texts.iter().filter(|(p, _)| p != "xtask/src/affected.rs") {
        let Some(m) = xtask_module(p) else { continue };
        let Some(n) = examples.iter().find(|n| text.contains(&format!("\"{n}\"")) || text.contains(&format!("examples/{n}.rs"))) else { continue };
        for line in main.lines().filter(|l| l.contains("t.time(\"")) {
            let Some(call) = line.split(&format!("|| {m}::")).nth(1) else { continue };
            let func = call.split('(').next().unwrap_or_default();
            let step = line.split('"').nth(1).unwrap_or_default();
            let arm = format!("=> {m}::{func}(");
            let Some(cmd) = main.lines().find(|l| l.contains(&arm)).and_then(|l| l.trim().strip_prefix('"')).and_then(|l| l.split('"').next()) else {
                return Err(format!("the `{step}` step of `cargo xtask test` builds example `{n}` ({p}), but no `cargo xtask` command runs `{m}::{func}` alone"));
            };
            steps.insert(cmd.to_string(), format!("example `{n}` is built and run by the `{step}` step ({p})"));
        }
    }
    Ok(steps)
}

/// GATE-TIER-3: the targets of `krate` whose own source names a non-Rust file `parts` of a `tests/` support directory
/// (`oracle/aio_diff.c`), by file stem, or names a non-Rust file of that directory that names it (`aio_run.sh`).
/// `None` (every target naming the directory, as before) for a Rust file (reached through `mod`), a file a Rust file
/// of the directory names, or a file no target's own source names.
fn support_namers(repo: &Repo, dir: &str, krate: &str, parts: &[&str], f: &str) -> Option<BTreeSet<String>> {
    if parts.len() < 2 || f.ends_with(".rs") {
        return None;
    }
    let stem = |p: &str| -> String {
        let file = p.rsplit('/').next().unwrap_or(p);
        file.split('.').next().unwrap_or(file).to_string()
    };
    let prefix = format!("{dir}/tests/{}/", parts[0]);
    let mut stems = BTreeSet::from([stem(f)]);
    for (p, t) in repo.support_texts.range(prefix.clone()..).take_while(|(p, _)| p.starts_with(&prefix)) {
        if p != f && t.contains(&stem(f)) {
            if p.ends_with(".rs") {
                return None;
            }
            stems.insert(stem(p));
        }
    }
    let namers: BTreeSet<String> = repo.targets.iter().filter(|t| t.krate == krate && t.support.contains(parts[0]) && stems.iter().any(|s| t.text[..t.own].contains(s.as_str()))).map(|t| t.name.clone()).collect();
    (!namers.is_empty()).then_some(namers)
}

/// AFFECTED-SELECTION-FOLLOWUPS: the files of `cands` (the Rust files of a target's support directories, relative
/// paths) that a Rust source `text` brings into its test target, read per line outside `//` comments:
/// * a line that names a candidate's file name (`#[path = "support/oracle.rs"]`, `include!("x.rs")`, a path in a
///   string): that candidate;
/// * a module declaration without a path (`mod common;`, `pub mod kernel;`): every candidate named `<m>.rs` or
///   `<m>/mod.rs`, whichever directory it is in.
///
/// Both over-approximate (another directory's file of the same name, a name in a string read at run time): more
/// targets, never fewer. `None` when a line includes a file (`#[path`, `include!`, `include_str!`, `include_bytes!`)
/// without a string literal (a path this reading cannot see), or a module declaration names a support directory that
/// holds no `mod.rs`.
fn support_edges<'c>(text: &str, cands: &[&'c str]) -> Option<Vec<&'c str>> {
    let mut out = Vec::new();
    for l in text.lines().map(str::trim).filter(|l| !l.starts_with("//")) {
        if ["#[path", "include!(", "include_str!(", "include_bytes!("].iter().any(|k| l.contains(k)) && !l.contains('"') {
            return None;
        }
        if l.contains(".rs") {
            out.extend(cands.iter().filter(|c| l.contains(c.rsplit('/').next().unwrap_or(c))));
        }
        let decl = ["pub(crate) mod ", "pub(super) mod ", "pub mod ", "mod "].iter().find_map(|k| l.strip_prefix(k));
        if let Some(m) = decl.and_then(|m| m.strip_suffix(';')).map(str::trim).filter(|m| is_ident(m)) {
            let (file, dir, sub) = (format!("/{m}.rs"), format!("/{m}/mod.rs"), format!("/{m}/"));
            let before = out.len();
            out.extend(cands.iter().filter(|c| c.ends_with(&file) || c.ends_with(&dir)));
            // A module named as a support directory that holds no `mod.rs`: what it brings in cannot be told.
            if out.len() == before && cands.iter().any(|c| c.contains(&sub)) {
                return None;
            }
        }
    }
    out.sort_unstable();
    out.dedup();
    Some(out)
}

/// AFFECTED-SELECTION-FOLLOWUPS: the targets of `krate` that compile a Rust file `f` of a `tests/` support directory
/// `parts[0]` (`Target::uses` holds it), with every target naming the directory whose `uses` cannot be told. `None`
/// (every target naming the directory, as before) for a non-Rust file, or a file not in the tree that no target is
/// known to compile (deleted or renamed: a target may still include it by its old path).
///
/// SELECT-CORE-SUPPORT-HELPER: a file in the tree (`Repo::support_rust`) that no target compiles selects only the
/// targets whose `uses` cannot be told (often none): core's `support/verdict.rs`, included only by niji-math's tests
/// (selected by path elsewhere), selected all 154 core targets before. `uses` is read from the tree at selection
/// time, so a target that starts compiling the file is selected the day it does.
fn support_users(repo: &Repo, krate: &str, parts: &[&str], f: &str) -> Option<BTreeSet<String>> {
    if parts.len() < 2 || !f.ends_with(".rs") {
        return None;
    }
    let naming = || repo.targets.iter().filter(|t| t.krate == krate && t.support.contains(parts[0]));
    if !repo.support_rust.contains(f) && !naming().any(|t| t.uses.as_ref().is_some_and(|u| u.contains(f))) {
        return None;
    }
    Some(naming().filter(|t| t.uses.as_ref().is_none_or(|u| u.contains(f))).map(|t| t.name.clone()).collect())
}

/// GATE-TIER-3b: the C entry points through which an oracle program prints the output its test compares.
const ORACLE_OUTPUT: &[&str] = &["printf", "fprintf", "vprintf", "vfprintf", "dprintf", "puts", "fputs", "putchar", "fputc", "putc", "fwrite", "fflush"];

/// GATE-TIER-3b: the first non-Rust file of `t`'s support directories that its own source names by stem and that
/// calls one of `syms` (`name(`) (path, symbol).
fn support_c_call<'a>(repo: &'a Repo, t: &Target, syms: &BTreeSet<&'a str>) -> Option<(&'a str, &'a str)> {
    let dir = &repo.crates.iter().find(|c| c.name == t.krate)?.dir;
    let own = &t.text[..t.own];
    for s in &t.support {
        let prefix = format!("{dir}/tests/{s}/");
        for (p, text) in repo.support_texts.range(prefix.clone()..).take_while(|(p, _)| p.starts_with(&prefix)) {
            let file = p.rsplit('/').next().unwrap_or(p);
            let stem = file.split('.').next().unwrap_or(file);
            if p.ends_with(".rs") || stem.is_empty() || !own.contains(stem) {
                continue;
            }
            if let Some(sym) = syms.iter().find(|w| text.match_indices(&format!("{w}(")).any(|(i, _)| !text[..i].ends_with(|c: char| c.is_ascii_alphanumeric() || c == '_'))).copied() {
                return Some((p.as_str(), sym));
            }
        }
    }
    None
}

/// The crate whose build script compiles `csys/` and links it (checked by a unit test).
const CSYS_CRATE: &str = "niji-boundary";

/// An assembly source of csys: its symbols are followed to the Rust files (and conformance
/// programs) that use them, and each user is selected as if it had changed. FULL whenever the
/// file cannot be mapped: new or deleted, generated, a macro or include that can define symbols,
/// a symbol that may be part of the exported C ABI (not `niji_`), a symbol used by another
/// csys source, a link list, xtask, or a C header other than as a prototype, or no user at all.
/// The `niji_*` function names whose one-line declarations are all that the diff changes in `file`. `None` when
/// any changed line is something else (a struct, a macro, a multi-line declaration, a type) or nothing is found:
/// a structural header change cannot be mapped to symbols.
fn header_symbols(diff: &str, file: &str) -> Option<Vec<String>> {
    let mut inside = false;
    let mut out: BTreeSet<String> = BTreeSet::new();
    for l in diff.lines() {
        if l.starts_with("diff --git ") {
            inside = l.ends_with(&format!(" b/{file}"));
        } else if inside && !l.starts_with("+++") && !l.starts_with("---") && (l.starts_with('+') || l.starts_with('-')) {
            let t = l[1..].trim();
            if t.is_empty() || t.starts_with("/*") || t.starts_with("//") || t.starts_with('*') || t.ends_with("*/") {
                continue;
            }
            let (head, _) = t.split_once('(')?;
            let name = head.trim_end().rsplit(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).next()?;
            if !t.ends_with(';') || !name.starts_with("niji_") || t.contains('{') || head.starts_with('#') {
                return None;
            }
            out.insert(name.to_string());
        }
    }
    if out.is_empty() { None } else { Some(out.into_iter().collect()) }
}

/// TOOLS-7 (3): a changed `csys/include/*.h` whose diff only adds, removes or edits one-line declarations of symbols
/// that csys assembly sources define is selected like those sources' symbols (their Rust and conformance users, the
/// tests naming the header), not FULL. `false` (the caller escalates) for anything it cannot map.
fn header_map(repo: &Repo, f: &str, sel: &mut Selection) -> bool {
    let Some(symbols) = repo.hdr_diff.as_deref().and_then(|d| header_symbols(d, f)) else { return false };
    let mut users: BTreeSet<&str> = BTreeSet::new();
    for s in &symbols {
        let Some(refs) = repo.csys_refs.get(s) else { return false };
        for r in refs.iter().filter(|r| r.file != f) {
            if r.decl && (r.file.ends_with(".rs") || r.file.starts_with("csys/include/") || r.file.starts_with("include/")) {
                continue;
            }
            let rust = r.file.starts_with("crates/") && r.file.ends_with(".rs");
            let program = r.file.starts_with("conformance/c/") && r.file.ends_with(".c");
            if !(rust || program || r.file.starts_with("csys/src/") && r.file.ends_with(".S")) {
                return false;
            }
            if rust || program {
                users.insert(&r.file);
            }
        }
    }
    if users.is_empty() {
        return false;
    }
    sel.notes.push(format!("{f}: only declarations of {} changed; used by {}; each is selected as if it changed, plus K5", symbols.join(", "), users.iter().copied().collect::<Vec<_>>().join(", ")));
    add(&mut sel.clippy, CSYS_CRATE.to_string(), &format!("{f} changed (compiled by its build script)"));
    let file = f.rsplit('/').next().unwrap_or(f);
    for t in repo.targets.iter().filter(|t| t.text.contains(file)) {
        add(&mut sel.tests, (t.krate.clone(), t.name.clone()), &format!("{f}: the test names the header"));
    }
    for u in users {
        csys_user(repo, f, u, &symbols, sel);
    }
    true
}

/// TOOLS-21 (coordinator decision, DIRECT tier only): the exported C-ABI symbols defined in `csys/src/machine/` whose
/// behaviour the machine tests pin, each with the test targets (crate `niji-boundary`) that call it. In the direct
/// tier a listed symbol selects these targets plus the conformance programs that name it instead of escalating to FULL
/// (rule 6); any other non-`niji_` symbol stays FULL, and `--tier full` / the wide tier are unchanged.
const MACHINE_EXPORTS: &[(&str, &str, &[&str])] = &[
    ("once.S", "pthread_once", &["s22_threads_symbols"]),
    ("once.S", "__pthread_once", &["s22_threads_symbols"]),
    ("once.S", "call_once", &["s22_threads_symbols"]),
    ("vfork.S", "vfork", &["s18_processes_symbols"]),
    ("vfork.S", "__vfork", &["s18_processes_symbols"]),
    ("fold.S", "memmove", &["machine_scanners", "small_copy", "s04_strings_symbols"]),
    ("fold.S", "memcpy", &["machine_scanners", "small_copy", "s04_strings_symbols"]),
    ("fold.S", "mempcpy", &["small_copy", "s04_strings_symbols"]),
    ("fold.S", "__mempcpy", &["s04_strings_symbols"]),
    ("fold.S", "memset", &["machine_scanners", "small_copy", "s04_strings_symbols"]),
    ("fold.S", "memcmp", &["machine_scanners", "scanner_races", "small_copy", "s04_strings_symbols"]),
    ("fold.S", "bcmp", &["machine_scanners", "s04_strings_symbols"]),
    ("fold.S", "__memcmpeq", &["machine_scanners", "s04_strings_symbols"]),
    ("scan.S", "memchr", &["machine_scanners", "scanner_races", "s04_strings_symbols"]),
    ("scan.S", "strcmp", &["machine_scanners", "scanner_races", "s04_strings_symbols"]),
    ("scan.S", "rawmemchr", &["machine_scanners", "s04_strings_symbols"]),
    ("scan.S", "strchr", &["machine_scanners", "s04_strings_symbols"]),
    ("scan.S", "index", &["machine_scanners", "s04_strings_symbols"]),
    ("scan.S", "strchrnul", &["machine_scanners", "s04_strings_symbols"]),
    ("scan.S", "strncmp", &["machine_scanners", "s04_strings_symbols"]),
    ("scan.S", "strstr", &["strstr_find", "s04_strings_symbols"]),
    ("scan.S", "__rawmemchr", &["s04_strings_symbols"]),
    ("scan.S", "memrchr", &["machine_scanners", "s04_strings_symbols"]),
    ("scan.S", "strcpy", &["machine_scanners", "s04_strings_symbols"]),
    ("scan.S", "__strcpy_chk", &["s04_strings_symbols"]),
    ("scan.S", "stpcpy", &["s04_strings_symbols"]),
    ("scan.S", "__stpcpy", &["s04_strings_symbols"]),
    ("scan.S", "__stpcpy_chk", &["s04_strings_symbols"]),
    ("scan.S", "strncpy", &["s04_strings_symbols"]),
    ("scan.S", "__strncpy_chk", &["s04_strings_symbols"]),
    ("scan.S", "stpncpy", &["s04_strings_symbols"]),
    ("scan.S", "__stpncpy", &["s04_strings_symbols"]),
    ("scan.S", "__stpncpy_chk", &["s04_strings_symbols"]),
];

/// CSYS-MAP-2 (`cargo xtask static`, check `machine-exports`): every exported (non-`niji_`) symbol that a file named in
/// `MACHINE_EXPORTS` defines must be listed there, mapped to existing `niji-boundary` targets that name it. One-sided on
/// purpose: an entry whose symbol the file does not define (yet) is allowed, so the map can land before or after the
/// branch that adds the export; the developer adding an export to a listed file gets this message in the same commit.
/// Files not in the list (setjmp.S, context.S, entry.S, ...) are not checked: their exports stay FULL by design.
pub fn machine_exports_check(root: &Path) -> Result<(), String> {
    machine_exports_problems(&Repo::load(root)).map_or(Ok(()), |p| Err(p.join("\n")))
}

fn machine_exports_problems(repo: &Repo) -> Option<Vec<String>> {
    let files: BTreeSet<&str> = MACHINE_EXPORTS.iter().map(|(f, _, _)| *f).collect();
    let mut out = Vec::new();
    for file in files {
        let path = format!("csys/src/machine/{file}");
        let Some(c) = repo.csys.get(&path) else { continue };
        let Some(symbols) = c.symbols.as_ref() else {
            out.push(format!("{path}: its symbols cannot be read (see csys_symbols); MACHINE_EXPORTS cannot map it"));
            continue;
        };
        for s in symbols.iter().filter(|s| !s.starts_with("niji_")) {
            match MACHINE_EXPORTS.iter().find(|(f, x, _)| *f == file && x == s) {
                None => out.push(format!("{path} defines exported `{s}`, which MACHINE_EXPORTS (xtask/src/affected.rs) lacks: add (\"{file}\", \"{s}\", &[<niji-boundary test targets that call it>]) in the same commit")),
                Some((_, _, [])) => out.push(format!("{path}: MACHINE_EXPORTS maps `{s}` to no test target")),
                Some((_, _, targets)) => {
                    for t in targets.iter() {
                        let tgt = repo.targets.iter().find(|x| x.krate == CSYS_CRATE && x.name == *t);
                        if !tgt.is_some_and(|x| is_word(&x.text, s)) {
                            out.push(format!("{path}: MACHINE_EXPORTS maps `{s}` to {t}, which does not exist in {CSYS_CRATE} or does not name `{s}`"));
                        }
                    }
                }
            }
        }
    }
    if out.is_empty() { None } else { Some(out) }
}

/// CSYS-MAP-4 (`cargo xtask machine-exports --list [<tree>]`): every exported (non-`niji_`) symbol any `csys/src/machine/*.S`
/// of the tree defines that `MACHINE_EXPORTS` does not map, one line each, `file symbol (listed file|unlisted file: FULL by design)`.
/// Same symbol reading and same map lookup as the `machine-exports` static check; informational (exit 0), runnable on any tree.
pub fn machine_exports_list(root: &Path) -> Result<(), String> {
    let repo = Repo::load(root);
    let mut n = 0;
    for (path, c) in repo.csys.iter().filter(|(p, _)| p.starts_with("csys/src/machine/") && p.ends_with(".S")) {
        let file = path.trim_start_matches("csys/src/machine/");
        let Some(symbols) = c.symbols.as_ref() else {
            println!("{file} (symbols unreadable statically: macro/include/.set; every export stays FULL)");
            continue;
        };
        let listed = MACHINE_EXPORTS.iter().any(|(f, _, _)| *f == file);
        for s in symbols.iter().filter(|s| !s.starts_with("niji_") && !MACHINE_EXPORTS.iter().any(|(f, x, _)| *f == file && x == s)) {
            n += 1;
            println!("{file} {s} ({} file)", if listed { "listed" } else { "unlisted" });
        }
    }
    println!("{n} exported symbol(s) not in MACHINE_EXPORTS");
    Ok(())
}

/// The fixed test targets of exported symbol `s` defined in `f` (`MACHINE_EXPORTS`); `None`: not listed (FULL).
fn machine_export(f: &str, s: &str) -> Option<&'static [&'static str]> {
    let file = f.strip_prefix("csys/src/machine/")?;
    MACHINE_EXPORTS.iter().find(|(x, y, t)| *x == file && *y == s && !t.is_empty()).map(|(_, _, t)| *t)
}

/// XTASK-PRECHECK-SKIP-ASM-AFFECTED: xtask steps that name a csys symbol to find it in what they build and run
/// (`cargo xtask <command>`); a symbol named there selects the command (with the products), not FULL.
const XTASK_ASM_STEPS: &[(&str, &str)] = &[("xtask/src/native_examples.rs", "native")];

/// XTASK-PRECHECK-SKIP-ASM-AFFECTED: the loader's test targets, (crate, name prefix): what reaches code linked into
/// ld.so only (`ld_names.S`) or used only by the loader (`tool.S`, through `crates/boundary/src/ld/`).
const LOADER_TARGETS: &[(&str, &str)] = &[("niji-boundary", "dl_"), ("niji-boundary", "ld"), ("niji-ld", "dl"), ("niji-ld", "ld")];

/// XTASK-PRECHECK-SKIP-ASM-AFFECTED: an exported C symbol of `f` that `MACHINE_EXPORTS` does not list (direct tier):
/// the test targets that name it, the conformance programs that call it, and, when `spec/symbols.tsv` lists it, the
/// targets and programs of its spec section (the products tests reach an entry through its section, as
/// `narrow_direct` selects them for a Rust entry). `Err(symbol)` when nothing reaches one of them (the caller
/// escalates).
fn abi_reach<'a>(repo: &Repo, f: &str, abi: &[&'a str], sel: &mut Selection) -> Result<(), &'a str> {
    for &s in abi {
        let sec = repo.abi_sections.get(s).copied();
        let mut n = 0;
        for t in &repo.targets {
            let why = if is_word(&t.text, s) {
                format!("{f}: the test names exported `{s}`")
            } else if let Some(x) = sec.filter(|x| t.sections.contains(x)) {
                format!("{f}: exported `{s}` is of spec section {x} (spec/symbols.tsv), which the test carries")
            } else {
                continue;
            };
            n += 1;
            add(&mut sel.tests, (t.krate.clone(), t.name.clone()), &why);
        }
        let callers: BTreeSet<&str> = repo.csys_refs.get(s).into_iter().flatten().filter(|r| !r.decl && r.file.starts_with("conformance/c/") && r.file.ends_with(".c")).map(|r| r.file["conformance/c/".len()..].trim_end_matches(".c")).collect();
        for c in &repo.conf {
            let why = if callers.contains(c.name.as_str()) {
                format!("{f}: the program calls exported `{s}`")
            } else if let Some(x) = sec.filter(|x| c.sections.contains(x)) {
                format!("{f}: exported `{s}` is of spec section {x} (spec/symbols.tsv), which the program carries")
            } else {
                continue;
            };
            n += 1;
            add(&mut sel.conf, c.name.clone(), &why);
        }
        if n == 0 {
            return Err(s);
        }
    }
    sel.notes.push(format!("{f}: exported {} (not in MACHINE_EXPORTS): the tests and programs that name them or carry their spec section", abi.join(", ")));
    Ok(())
}

/// XTASK-PRECHECK-SKIP-ASM-AFFECTED: the test targets whose source names assembly file `f` (its file name) or one of
/// `names`.
fn asm_namers(repo: &Repo, f: &str, names: &[String], sel: &mut Selection) {
    let file = f.rsplit('/').next().unwrap_or(f);
    for t in &repo.targets {
        let why = if t.text.contains(file) {
            format!("{f}: the test names the file")
        } else if let Some(w) = names.iter().find(|w| is_word(&t.text, w)) {
            format!("{f}: the test names `{w}`")
        } else {
            continue;
        };
        add(&mut sel.tests, (t.krate.clone(), t.name.clone()), &why);
    }
}

/// XTASK-PRECHECK-SKIP-ASM-AFFECTED (direct tier): a start object source (`csys/start/*.S`) or the owner shims
/// (`csys/owner/owner.S`): the test targets that name the file or its stem (`crti`, `gcrt1`: the products tests that
/// link them) and clippy of the crate whose build compiles csys; for the owner shims (linked into libc.so.6, which
/// the dynamic-link programs load) also every conformance program. A conformance program links `niji-crt1.o` or
/// `niji-rcrt1.o` alone (`conformance/run.sh`, `-nostdlib`; both from `machine/entry.S`), never a `csys/start`
/// object, so a start object is not selected for them; one no test names stays FULL. The wide and full tiers still
/// escalate.
fn crt_map(repo: &Repo, f: &str, sel: &mut Selection) {
    if !sel.direct {
        return sel.full.push(format!("{f}: csys/ (the C layer under everything; only its assembly sources are mapped)"));
    }
    let file = f.rsplit('/').next().unwrap_or(f);
    let before = sel.tests.len();
    asm_namers(repo, f, &[file.trim_end_matches(".S").to_string()], sel);
    add(&mut sel.clippy, CSYS_CRATE.to_string(), &format!("{f} changed"));
    if f == crate::so::OWNER_SHIMS {
        sel.all_conf(repo, &format!("{f}: linked into libc.so.6, which the dynamic-link programs load"));
        sel.notes.push(format!("{f}: linked into libc.so.6 (owner shims): every conformance program and the tests naming it"));
    } else if sel.tests.len() == before {
        sel.full.push(format!("{f}: a start object no test names"));
    } else {
        sel.notes.push(format!("{f}: a start object, linked only by the tests naming it (conformance programs link niji-crt1.o or niji-rcrt1.o alone)"));
    }
}

fn csys_map(repo: &Repo, f: &str, sel: &mut Selection) {
    csys_map_in(repo, f, sel, &mut BTreeSet::new());
}

/// `csys_map` for `f`; `seen` holds the machine files already mapped (a sibling `.S` naming `f`'s symbols is mapped as
/// if it changed, direct tier only, TOOLS-21).
fn csys_map_in(repo: &Repo, f: &str, sel: &mut Selection, seen: &mut BTreeSet<String>) {
    seen.insert(f.to_string());
    let direct = sel.direct;
    let mut siblings: BTreeSet<&str> = BTreeSet::new();
    let full = |sel: &mut Selection, why: String| sel.full.push(format!("{f}: {why}"));
    let Some(cf) = repo.csys.get(f) else {
        return full(sel, "a csys file not in the tree (new or deleted): cannot map its symbols".into());
    };
    if cf.generated {
        return full(sel, "generated by `cargo xtask csys-gen` (its check runs in the full gate)".into());
    }
    let Some(symbols) = cf.symbols.as_ref().filter(|s| !s.is_empty()) else {
        // XTASK-PRECHECK-SKIP-ASM-AFFECTED: FULL stays (the train's), and the direct tier adds the tests that name the
        // file or one of its `niji_` names, which the bounded set alone did not run.
        if direct {
            asm_namers(repo, f, &cf.labels, sel);
        }
        return full(sel, "a csys source whose symbols cannot be read statically (C, or a macro/include/.set)".into());
    };
    let mut users: BTreeSet<&str> = BTreeSet::new();
    let mut exported: Vec<(&str, &[&str])> = Vec::new();
    let mut abi: Vec<&str> = Vec::new();
    let mut steps: BTreeSet<&str> = BTreeSet::new();
    let mut layout: BTreeSet<&str> = BTreeSet::new();
    for s in symbols {
        if !s.starts_with("niji_") {
            match machine_export(f, s).filter(|_| sel.direct) {
                Some(t) => {
                    exported.push((s, t));
                    continue;
                }
                // XTASK-PRECHECK-SKIP-ASM-AFFECTED: an exported symbol `MACHINE_EXPORTS` does not list is reached
                // through the C ABI, by the tests and programs that name it and those of its spec section
                // (`abi_reach`); its word occurrences elsewhere (`read`, `close`) are not callers of this definition.
                None if direct => {
                    abi.push(s);
                    continue;
                }
                None => return full(sel, format!("defines `{s}`, which may be part of the exported C ABI")),
            }
        }
        for r in repo.csys_refs.get(s).into_iter().flatten().filter(|r| r.file != f) {
            let header = r.file.starts_with("csys/include/") || r.file.starts_with("include/");
            if r.decl && (r.file.ends_with(".rs") || header) {
                continue;
            }
            let rust = r.file.starts_with("crates/") && r.file.ends_with(".rs");
            let program = r.file.starts_with("conformance/c/") && r.file.ends_with(".c");
            let sibling = r.file.starts_with("csys/src/machine/") && r.file.ends_with(".S");
            // A static checker of the csys source names its symbols to find them; it runs in `cargo xtask static`
            // and `so`, which every gate runs, so it selects nothing more (D-X.34).
            if STATIC_CHECKERS.contains(&r.file.as_str()) {
                continue;
            }
            if LAYOUT_CONSUMERS.contains(&r.file.as_str()) {
                layout.insert(&r.file);
                continue;
            }
            if sibling && direct && f.starts_with("csys/src/machine/") {
                siblings.insert(&r.file);
                continue;
            }
            // XTASK-PRECHECK-SKIP-ASM-AFFECTED: an xtask step that names the symbol (`native_examples.rs` finds
            // `niji_machine_barrier` in the built examples) is selected with its products; its Rust users still count.
            if let Some((_, cmd)) = XTASK_ASM_STEPS.iter().find(|(p, _)| *p == r.file).filter(|_| direct) {
                steps.insert(cmd);
                continue;
            }
            if !(rust || program) {
                return full(sel, format!("`{s}` is named by `{}` (not a Rust or conformance source)", r.file));
            }
            users.insert(&r.file);
        }
    }
    // XTASK-PRECHECK-SKIP-ASM-AFFECTED: a file the product build links into ld.so (`so.rs` names it) whose symbols no
    // source uses (`ld_names.S`: ld.so's own `strcmp`), or whose Rust users are all loader code
    // (`crates/boundary/src/ld/`, `tool.S`), is reached through the loader: its targets run (`LOADER_TARGETS`).
    let linked_into_ld = repo.xtask_texts.iter().any(|(p, t)| p == "xtask/src/so.rs" && t.contains(&format!("\"{f}\"")));
    let loader = direct && f.starts_with("csys/src/machine/") && ((users.is_empty() && linked_into_ld) || (!users.is_empty() && users.iter().all(|u| u.starts_with("crates/boundary/src/ld/"))));
    if users.is_empty() && exported.is_empty() && siblings.is_empty() && abi.is_empty() && steps.is_empty() && !loader {
        return full(sel, "no Rust or conformance source uses its symbols".into());
    }
    if !abi.is_empty()
        && let Err(s) = abi_reach(repo, f, &abi, sel) {
            return full(sel, format!("defines `{s}`, which may be part of the exported C ABI, and no test or conformance program names it nor carries its spec section"));
        }
    for cmd in &steps {
        sel.xtask_cmds.insert(cmd.to_string());
        sel.example_steps = true;
        sel.notes.push(format!("{f}: its symbols are named by the xtask step `cargo xtask {cmd}`, selected with the products it links against"));
    }
    if loader {
        for t in repo.targets.iter().filter(|t| LOADER_TARGETS.iter().any(|(k, p)| t.krate == *k && t.name.starts_with(p))) {
            add(&mut sel.tests, (t.krate.clone(), t.name.clone()), &format!("{f}: linked into ld.so; reached through the loader (LOADER_TARGETS)"));
        }
        sel.notes.push(format!("{f}: loader code (linked into ld.so by `cargo xtask so`, used by no source or only by crates/boundary/src/ld/): the loader targets"));
    }
    for (s, targets) in &exported {
        for t in targets.iter() {
            add(&mut sel.tests, (CSYS_CRATE.to_string(), t.to_string()), &format!("{f}: `{s}` is a listed machine export (TOOLS-21)"));
        }
        for r in repo.csys_refs.get(*s).into_iter().flatten().filter(|r| !r.decl && r.file.starts_with("conformance/c/") && r.file.ends_with(".c")) {
            let stem = r.file["conformance/c/".len()..].trim_end_matches(".c");
            add(&mut sel.conf, stem.to_string(), &format!("{f}: the program calls the listed machine export `{s}`"));
        }
    }
    if !exported.is_empty() {
        sel.notes.push(format!("{f}: listed machine exports ({}) select their fixed machine tests and calling conformance programs", exported.iter().map(|(s, _)| *s).collect::<Vec<_>>().join(", ")));
    }
    if !layout.is_empty() {
        sel.xtask_cmds.insert(LAYOUT_CHECK.to_string());
        sel.notes.push(format!("{f}: its symbols are named by the layout contracts ({}): `cargo xtask {LAYOUT_CHECK}` on the products (D-X.48)", layout.into_iter().collect::<Vec<_>>().join(", ")));
    }
    sel.notes.push(format!("{f}: its symbols ({}) are used by {}; each is selected as if it changed", symbols.join(", "), users.iter().copied().collect::<Vec<_>>().join(", ")));
    add(&mut sel.clippy, CSYS_CRATE.to_string(), &format!("{f} changed (compiled by its build script)"));
    let file = f.rsplit('/').next().unwrap_or(f);
    for t in repo.targets.iter().filter(|t| t.text.contains(file)) {
        add(&mut sel.tests, (t.krate.clone(), t.name.clone()), &format!("{f}: the test names the file"));
    }
    for u in users {
        csys_user(repo, f, u, symbols, sel);
    }
    for s in siblings {
        if !seen.contains(s) {
            sel.notes.push(format!("{f}: its symbols are named by the machine file {s}, mapped as if it changed (TOOLS-21)"));
            csys_map_in(repo, s, sel, seen);
        }
    }
}

/// Whether a definition of function `w` in rustfmt-formatted `text` sits in a trait or a trait
/// impl block (an enclosing, less indented line starting `impl ... for` or `trait`).
fn in_trait(text: &str, w: &str) -> bool {
    let lines: Vec<&str> = text.lines().collect();
    let indent = |l: &str| l.len() - l.trim_start().len();
    lines.iter().enumerate().filter(|(_, l)| l.contains(&format!("fn {w}(")) || l.contains(&format!("fn {w}<"))).any(|(i, l)| {
        let mut ind = indent(l);
        for m in lines[..i].iter().rev().filter(|m| !m.trim().is_empty()) {
            if indent(m) < ind {
                ind = indent(m);
                let t = m.trim_start().trim_start_matches("pub ").trim_start_matches("unsafe ");
                if (t.starts_with("impl") && t.contains(" for ")) || t.starts_with("trait ") {
                    return true;
                }
            }
        }
        false
    })
}

fn is_word(text: &str, w: &str) -> bool {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).any(|x| x == w)
}

/// A function span of a rustfmt-formatted source: name, first and last line, C entry point.
type Span = (String, usize, usize, bool);

/// The functions of a rustfmt-formatted `text` that name one of `words`, closed over the other
/// functions of the same text that name those (a helper calling the user is affected too).
/// Spans follow indentation: a `fn` line to the first `}` line at its indentation. `None` when
/// unsure: an occurrence outside every function, a span that does not close, or an affected
/// function that is a C entry point (`extern "C"`, `no_mangle`, `export_name`, `export!`),
/// which C reaches without a Rust caller.
fn affected_fns(text: &str, words: &[String]) -> Option<BTreeSet<String>> {
    let lines: Vec<&str> = text.lines().collect();
    let indent = |l: &str| l.len() - l.trim_start().len();
    let fn_name = |l: &str| -> Option<String> {
        let t = l.trim_start();
        let i = t.find("fn ")?;
        if !t[..i].split_whitespace().all(|w| matches!(w, "pub" | "pub(crate)" | "pub(super)" | "const" | "unsafe" | "safe" | "async" | "extern" | "\"C\"" | "\"C-unwind\"")) {
            return None;
        }
        let name: String = t[i + 3..].chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
        (!name.is_empty()).then_some(name)
    };
    let mut spans: Vec<Span> = Vec::new();
    for (i, l) in lines.iter().enumerate() {
        let Some(name) = fn_name(l) else { continue };
        if l.trim_end().ends_with(';') {
            continue;
        }
        let ind = indent(l);
        let mut end = None;
        if l.trim_end().ends_with('}') && l.contains('{') {
            end = Some(i);
        } else {
            for (k, m) in lines.iter().enumerate().skip(i + 1) {
                if m.trim().is_empty() {
                    continue;
                }
                if indent(m) < ind {
                    return None;
                }
                if indent(m) == ind && m.trim_start().starts_with('}') {
                    end = Some(k);
                    break;
                }
            }
        }
        let end = end?;
        let attrs = lines[..i].iter().rev().take_while(|a| a.trim_start().starts_with("#[") || a.trim_start().starts_with("///")).any(|a| a.contains("no_mangle") || a.contains("export_name"));
        spans.push((name, i, end, attrs || l.contains("extern \"C") || l.contains("export!")));
    }
    let mut affected: BTreeSet<String> = BTreeSet::new();
    for (i, l) in lines.iter().enumerate() {
        if l.trim_start().starts_with("//") || !words.iter().any(|w| is_word(l, w)) {
            continue;
        }
        let around: Vec<&Span> = spans.iter().filter(|s| s.1 <= i && i <= s.2).collect();
        if around.is_empty() {
            return None;
        }
        affected.extend(around.iter().map(|s| s.0.clone()));
    }
    loop {
        let before = affected.len();
        for s in &spans {
            if !affected.contains(&s.0) && lines[s.1..=s.2].iter().any(|l| !l.trim_start().starts_with("//") && affected.iter().any(|w| is_word(l, w))) {
                affected.insert(s.0.clone());
            }
        }
        if affected.len() == before {
            break;
        }
    }
    if spans.iter().any(|s| s.3 && affected.contains(&s.0)) || affected.iter().any(|w| text.lines().any(|l| l.contains("export!") && is_word(l, w))) {
        return None;
    }
    Some(affected)
}

/// A Rust user `u` of the csys symbols of `f`. In a helper module (no spec section) of a
/// narrowed crate the users are followed at function granularity: the functions that call the
/// symbols (closed within the module), then every module and test that names one of those
/// functions, each module selected as if it changed. Anything else, or when unsure: `u` as if
/// it changed (rules 4 and 5).
fn csys_user(repo: &Repo, f: &str, u: &str, symbols: &[String], sel: &mut Selection) {
    let fallback = |sel: &mut Selection, why: &str| {
        sel.notes.push(format!("{f}: {u} followed as a changed file ({why})"));
        classify_path(repo, u, sel);
    };
    let Some(c) = repo.crate_of(u) else { return fallback(sel, "not in a crate") };
    let Some(inner) = u[c.dir.len() + 1..].strip_prefix("src/") else { return fallback(sel, "not under src") };
    let name = inner.split('/').next().unwrap_or(inner).trim_end_matches(".rs");
    if !NARROW.contains(&c.name.as_str()) || (c.name == "niji-boundary" && name == "posix") {
        return fallback(sel, "not a helper module of a narrowed crate");
    }
    let Some(node) = repo.nodes.iter().find(|n| n.krate == c.name && n.name == name && !n.root && n.section.is_none()) else {
        return fallback(sel, "a crate root or not a module");
    };
    let Some(fns) = affected_fns(&node.text, symbols) else { return fallback(sel, "its functions could not be delimited, or one is a C entry point") };
    let fn_list: Vec<String> = fns.into_iter().collect();
    // A trait method (`impl T for X`, or a default body in `trait T`) is called through the
    // trait without naming this module, which neither the module graph nor a name search sees.
    if let Some(w) = fn_list.iter().find(|w| in_trait(&node.text, w)) {
        // XTASK-PRECHECK-SKIP-ASM-AFFECTED (direct tier): the module as if it changed, which is the selection an edit of
        // the method's own body gets (`sys.rs` for `Machine::cpuid`); the wide tier still escalates.
        if sel.direct {
            return fallback(sel, &format!("`{w}` uses its symbols and is a trait method, reached through the trait: the selection an edit of its body gets"));
        }
        sel.full.push(format!("{f}: {u}: `{w}` uses its symbols and is a trait method (reached through the trait, not by name)"));
        return;
    }
    for root in repo.nodes.iter().filter(|r| r.root && r.krate == node.krate) {
        if root.reexports.iter().any(|st| st.contains(&node.name) || fn_list.iter().any(|w| st.contains(w))) {
            return fallback(sel, "re-exported at its crate root");
        }
    }
    // Another crate can call only a `pub` function (not `pub(crate)` or private); a macro body
    // (`macro_rules!`) expands in its users' crates, so one in the module counts as public.
    let public = node.text.contains("macro_rules!") || node.text.lines().map(str::trim_start).any(|l| l.starts_with("pub ") && fn_list.iter().any(|w| l.contains(&format!("fn {w}(")) || l.contains(&format!("fn {w}<"))));
    // A caller names the module (as the module graph sees it: `sys::`, or a word of a `use`)
    // and one of the functions.
    let names_module = |x: &Node| x.refs.contains(&(Some(node.krate.clone()), node.name.clone())) || (x.krate == node.krate && x.refs.contains(&(None, node.name.clone())));
    let callers: Vec<&Node> = repo.nodes.iter().filter(|x| !(x.krate == node.krate && x.name == node.name) && (x.krate == node.krate || (public && repo.may_use(&x.krate, &node.krate))) && names_module(x) && fn_list.iter().any(|w| is_word(&x.text, w))).collect();
    let tests: Vec<&Target> = repo.targets.iter().filter(|t| repo.may_use(&t.krate, &node.krate) && fn_list.iter().any(|w| is_word(&t.text, w))).collect();
    if fn_list.is_empty() || (callers.is_empty() && tests.is_empty()) {
        return fallback(sel, "no module names its affected functions");
    }
    sel.notes.push(format!("{f}: in {u} the functions {} use its symbols; followed into {}", fn_list.join(", "), callers.iter().map(|x| format!("{}::{}", x.krate, x.name)).collect::<Vec<_>>().join(", ")));
    add(&mut sel.libs, node.krate.clone(), &format!("{f}: unit tests of {u}"));
    for t in tests {
        add(&mut sel.tests, (t.krate.clone(), t.name.clone()), &format!("{f}: the test names a function of {u} that uses it"));
    }
    for x in callers {
        let why = format!("{f} (via {}::{})", node.name, x.name);
        if x.root || !NARROW.contains(&x.krate.as_str()) {
            sel.wide(repo, &x.krate, &why);
        } else {
            sel.narrow(repo, &x.krate, &x.name, &why);
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Git, output, running

fn git(root: &Path, args: &[&str]) -> Result<String, String> {
    let out = Command::new("git").current_dir(root).args(args).output().map_err(|e| format!("cannot run git: {e}"))?;
    if !out.status.success() {
        return Err(format!("git {}: {}", args.join(" "), String::from_utf8_lossy(&out.stderr).trim()));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// D-X.41: `git diff -U0` of `xtask/` (the working tree against the merge base with `base`, as `changed_files`).
/// `None` without git history or base (a VM tree: the caller keeps the sync's `.changed.xtask`, if any). An untracked
/// file is not in it, so it is never shown to be test-only.
fn git_xtask_diff(root: &Path, base: &str) -> Option<String> {
    git_base_diff(root, base, "xtask/")
}

/// `git diff -U0` of directory `dir` (the working tree against the merge base with `base`); `None` without git
/// history or base. Shared by the xtask diff (D-X.41) and the entry tables' diff (AFFECTED-LAYOUT-ROWS).
fn git_base_diff(root: &Path, base: &str, dir: &str) -> Option<String> {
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

fn print_selection(repo: &Repo, files: &[String], sel: &Selection) {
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
enum Outcome {
    Ok,
    Skipped,
    Failed,
}

/// TS-2b (TOOL-CLEAN, 2026-10-08): was this failed test step a failure ONLY because no test matched the selection?
/// `step_out` is THAT step's own output (never the cumulative log). nextest (through `xtask nextest`) then prints
/// `error: no tests to run` and the wrapper ends with `xtask nextest: ... failed: exit status: 4`; anything else
/// that looks like a failure (a failed test, a build error, another exit status, an unknown `error` line) keeps it
/// FAILED. An empty test binary in a run that has tests, or "0 passed / 0 failed" alone, is NOT this.
fn no_tests_only(step_out: &str) -> bool {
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

fn classify_step(success: bool, step_out: &str, allow_skip: bool) -> Outcome {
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
fn near_edge_report(log: &str) -> String {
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

/// The number of `SKIPPED <test>: <reason>` lines a log holds (TEST-SILENT-SKIPS): raw lines count once
/// each; a line the nextest report folded (`... (xN)`) counts N. The report's own heading and the
/// `SKIPPED lines:` summary do not start with `SKIPPED <word>:`.
fn count_skips(log: &str) -> u64 {
    log.lines()
        .filter_map(|l| {
            let l = l.trim_start().strip_prefix("SKIPPED ")?;
            if !l.contains(": ") || l.starts_with("lines:") {
                return None;
            }
            let n = l.strip_suffix(')').and_then(|r| r.rsplit_once(" (x")).and_then(|(_, n)| n.parse::<u64>().ok());
            Some(n.unwrap_or(1))
        })
        .sum()
}

/// A step's line, and for a failed test step the report of `failed_tests_report`, go to `out` (the console; a buffer in
/// the unit tests). `test_crate` is `Some(crate)` for a test step: it may be a skip (`no_tests_only`), and when it fails
/// its failing tests are named right under its FAIL line, before the next step starts (XTASK-AFFECTED-FAIL-EARLY).
fn step_out(root: &Path, log: &Path, label: &str, cmd: &mut Command, test_crate: Option<&str>, out: &mut dyn std::io::Write) -> Outcome {
    use std::io::Write;
    let allow_skip = test_crate.is_some();
    let started = Instant::now();
    // This step's own output starts where the log ends now (the classification never reads earlier steps).
    let from = fs::metadata(log).map_or(0, |m| m.len());
    let file = fs::OpenOptions::new().create(true).append(true).open(log);
    let (success, failed_to_start) = match file.and_then(|f| f.try_clone().map(|g| (f, g))) {
        Ok((out, err)) => {
            let _ = writeln!(&out, "== {label}");
            (cmd.current_dir(root).stdout(Stdio::from(out)).stderr(Stdio::from(err)).status().is_ok_and(|s| s.success()), false)
        }
        Err(e) => {
            eprintln!("cannot open {}: {e}", log.display());
            (false, true)
        }
    };
    let own = if failed_to_start || success || !allow_skip {
        String::new()
    } else {
        let bytes = fs::read(log).unwrap_or_default();
        String::from_utf8_lossy(&bytes[(from as usize).min(bytes.len())..]).into_owned()
    };
    let outcome = classify_step(success, &own, allow_skip);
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
        log_step_failed(log, label, "");
    }
    let _ = writeln!(out, "{:>6.1}s  {shown}  {label}{}", started.elapsed().as_secs_f64(), if outcome == Outcome::Skipped { "  (no test matched the selection: skipped, not failed)" } else { "" });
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
const EARLY_TESTS: usize = 10;
const EARLY_PANIC_LINES: usize = 5;
const EARLY_WIDTH: usize = 300;

/// The failing tests of a test step's own output, in order, each `<crate>[::<binary>] <test>` with the first lines of
/// its panic (empty when the output holds none). Two runners write it:
/// - nextest (through `xtask nextest`): a `<STATUS> [ 0.1s] (n/m) <binary id> <test>` line per test, a failing test's
///   captured output under header lines naming it, and at the end one `---- <binary id> <test> stdout ----` line per
///   failure (`nextest.rs`);
/// - `cargo test`: `Running <file> (<deps path>)` per binary, then `---- <test> stdout ----` followed by that test's
///   output for each failure; the name gets the binary of the `Running` line before it.
fn failed_tests(own: &str, krate: &str) -> Vec<(String, Vec<String>)> {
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
fn failed_tests_report(own: &str, krate: &str, log: &Path, first_line: usize) -> String {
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
fn log_step_failed(log: &Path, label: &str, why: &str) {
    use std::io::Write;
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(log) {
        let _ = writeln!(f, "STEP FAILED: {label}{}{}", if why.is_empty() { "" } else { ": " }, why.lines().next().unwrap_or(""));
    }
}

/// An in-process check (not a child command): its outcome is printed, and a failure is also written to the log.
fn check_logged(log: &Path, label: &str, r: Result<(), String>) -> Result<(), ()> {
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

fn step(root: &Path, log: &Path, label: &str, cmd: &mut Command) -> bool {
    step_out(root, log, label, cmd, None, &mut std::io::stdout()) == Outcome::Ok
}

/// TOOLS-7 (1): like `step`, and the step's own output (everything it appended to `log`) is also written to
/// `<root>/target/<name>`, so a failed step's FULL output (clippy: every error with its context, not only the
/// first error line of the summary) survives in one file. The file is removed first, so it is never a stale one.
fn step_saving(root: &Path, log: &Path, label: &str, cmd: &mut Command, name: &str) -> bool {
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
const CONF_TAIL_LINES: usize = 40;
/// A longer line of that output is cut to this many characters (one runaway line does not flood the console).
const CONF_TAIL_WIDTH: usize = 300;

/// D-X.27: the selected conformance programs as one step (`conformance/run.sh <name>...`): whether it passed, and when
/// it failed the report of `conformance_failures` (empty when it passed), which the caller prints to the console, where `cargo xtask plants` matches a plant's `msg:` (before, the console
/// named the step only, and a plant caught for the right reason by a program's own check was WARN-NO-MSG).
fn run_conformance(root: &Path, log: &Path, names: &[&str]) -> (bool, String) {
    let from = fs::metadata(log).map_or(0, |m| m.len());
    let mut cmd = Command::new("sh");
    cmd.arg("conformance/run.sh").args(names);
    let ok = step(root, log, &format!("conformance ({} programs)", names.len()), &mut cmd);
    if ok {
        return (true, String::new());
    }
    let bytes = fs::read(log).unwrap_or_default();
    let own = String::from_utf8_lossy(&bytes[(from as usize).min(bytes.len())..]).into_owned();
    (false, conformance_failures(&root.join("conformance").join("build"), &own))
}

/// Linux x86-64 signal numbers (kernel UAPI `asm/signal.h`), for a status of 128 + n.
fn signal_name(n: u32) -> Option<&'static str> {
    const NAMES: [&str; 31] = [
        "SIGHUP", "SIGINT", "SIGQUIT", "SIGILL", "SIGTRAP", "SIGABRT", "SIGBUS", "SIGFPE", "SIGKILL", "SIGUSR1", "SIGSEGV", "SIGUSR2", "SIGPIPE", "SIGALRM", "SIGTERM", "SIGSTKFLT", "SIGCHLD", "SIGCONT", "SIGSTOP", "SIGTSTP", "SIGTTIN", "SIGTTOU", "SIGURG", "SIGXCPU", "SIGXFSZ", "SIGVTALRM", "SIGPROF", "SIGWINCH", "SIGIO", "SIGPWR", "SIGSYS",
    ];
    NAMES.get((n as usize).wrapping_sub(1)).copied()
}

/// `status N, expected ...` of `run.sh`, with a status above 128 read as the shell does: death by signal N - 128.
fn describe_status(detail: &str) -> String {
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
fn conf_tail(what: &str, path: &Path) -> String {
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
fn conformance_failures(build: &Path, own: &str) -> String {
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
fn summary(log: &str) -> String {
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

fn run_selection(root: &Path, repo: &Repo, sel: &Selection, with_exports: bool, run: usize) -> Result<(), String> {
    let started = Instant::now();
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let log = root.join("target").join(run_log_name(run));
    let _ = fs::create_dir_all(root.join("target"));
    let _ = fs::remove_file(&log);
    let mut ok = true;
    let mut skipped: Vec<String> = Vec::new();
    // REPEAT-BUILD-ONCE: a later run of `--repeat` reruns the tests only; run 1 ran the checks and built the products.
    let rerun = !checks_in_run(run);
    if !rerun {
        run_prechecks_or_stop(root, &log, sel)?;
    }
    if !sel.full.is_empty() {
        println!("escalated to FULL: running the workspace clippy and `cargo xtask test`");
        // Step times (XTASK-TEST-STEP-TIMES): a `step:` line per step on the console, those `cargo xtask test` wrote
        // to the log among them, and the summary of all of them, slowest first.
        let mut times = crate::steptime::Steps::default();
        let (stubs_again, test_args) = full_steps(sel);
        if stubs_again {
            ok &= times.time("stubs", || step(root, &log, "stubs", Command::new(&cargo).args(["xtask", "stubs"])));
        }
        ok &= times.time("clippy-workspace", || step_saving(root, &log, "clippy --workspace", Command::new(&cargo).args(["clippy", "--workspace", "--all-targets", "--all-features", "--", "-D", "warnings"]), "clippy.log"));
        let from = fs::metadata(&log).map_or(0, |m| m.len());
        ok &= step(root, &log, &test_args.join(" "), Command::new(&cargo).args(&test_args[1..]));
        // GATE-VALIDATION-SH-TESTS: everything includes the validation self-tests (`cargo xtask test` does not run them).
        for s in VALIDATION_SELF_TESTS {
            ok &= times.time(s, || step(root, &log, &format!("validation self-test {s}"), Command::new("bash").arg(s)));
        }
        let bytes = fs::read(&log).unwrap_or_default();
        for (name, secs) in String::from_utf8_lossy(&bytes[(from as usize).min(bytes.len())..]).lines().filter_map(crate::steptime::parse) {
            // The remez binary's per-fit lines are parts of the `remez-check` step: shown, not summed again.
            if name.contains('/') {
                println!("{}", crate::steptime::line(name, Duration::from_secs_f64(secs)));
            } else {
                times.add(&format!("test/{name}"), Duration::from_secs_f64(secs));
            }
        }
        times.print_summary();
    } else {
        if sel.only {
            println!("ONLY mode: the named binaries, no stubs, policy checks or clippy. NOT A GATE.");
        } else if rerun {
            println!("repeat run {run}: the selected tests only (run 1 ran the stubs, policy checks and clippy)");
        } else {
            ok &= check_logged(&log, "stubs", crate::spec::stubs(root, false)).is_ok();
            // Each check on its own, so the log names every one that failed (TOOLS-9: a summary said "static checks
            // ok" while K5 had failed; the failing names were only in the console output).
            ok &= check_logged(&log, "purity", crate::policy::purity(root)).is_ok();
            ok &= check_logged(&log, "unsafe-audit", crate::policy::unsafe_audit(root)).is_ok();
            ok &= check_logged(&log, "csys-audit", crate::policy::csys_audit(root)).is_ok();
            if sel.k5 {
                ok &= check_logged(&log, "K5 (ffi.rs and niji_csys.h agree)", crate::csys::machine_decls_match(root)).is_ok();
            }
        }
        if !rerun && !sel.clippy.is_empty() {
            // The workspace, as the gate runs it: per-package feature unification differs and
            // would report (or hide) lints the gate does not. Incremental, so cheap.
            let mut cmd = Command::new(&cargo);
            cmd.args(["clippy", "--workspace", "--all-targets", "--all-features", "--", "-D", "warnings"]);
            ok &= step_saving(root, &log, &format!("clippy --workspace (changed: {})", sel.clippy.keys().cloned().collect::<Vec<_>>().join(", ")), &mut cmd, "clippy.log");
        }
        // Per crate: its unit tests and its selected targets, then (as the gate does, for the crates
        // that can link the boundary) again as libniji processes (PASS2-NATIVE-RUNNER) and, for the
        // targets of the interposed suite among them (`nextest::interposed`, ruling #6820), with
        // the exports interposed.
        let mut per: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for (c, t) in sel.tests.keys() {
            per.entry(c).or_default().push(t);
        }
        for c in sel.libs.keys() {
            per.entry(c).or_default();
        }
        let interpose = with_exports || (!sel.only && sel.clippy.keys().any(|c| matches!(c.as_str(), "niji-mem" | "niji-rt" | "niji-kernel" | "niji-abi" | "niji-boundary")));
        if !interpose {
            println!("note: the second pass (native and exports-interposed) runs for niji-boundary's selected tests and niji's clause tests only (no change in mem, rt, kernel, abi or boundary); --with-exports runs it for all");
        }
        // `niji`'s clause tests take caller-owned blocks (`getifaddrs`, `strdup`, ...) from the C
        // family, which is a poisoning libniji heap only in the second pass (the products' heap
        // natively, `pass2::products_perturb`; the test heap with the exports interposed): there its
        // poisoned frees catch a read after `free` (FREE-POISON-TESTS-2), so they always get the
        // second pass.
        // niji-boundary's selected targets and unit tests always get it (AFFECTED-COVERAGE): their code is the
        // products' code, so a change elsewhere that selects them (a niji module they call) reaches the products too,
        // and before this a test bug that shows only in a libniji process sat on next unseen by the direct tier.
        let second = |c: &str, ts: &[&str]| second_pass(interpose, c, ts);
        // The native pass runs on the products.
        let products = builds_products(root, repo, sel, per.iter().any(|(c, ts)| second(c, ts)));
        if products && rerun {
            println!("products: reusing the build of run 1 (repeat run {run} builds nothing)");
        }
        let products = builds_in_run(run, products);
        // AFFECTED-LAYOUT-ROWS-2: the products build, the xtask tests and the crates' test passes are the steps of one
        // bounded run (`run_steps`): a step starts when the steps it needs have ended, up to `step_slots` at a time
        // (memory and free CPUs); each step's output is printed and logged in one piece, in this order.
        let cpus = std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get);
        let host = host_free_cpus(&read(Path::new("/proc/stat")), &read(Path::new("/proc/loadavg")));
        let (slots, why) = step_slots(memory_room(), cpus, host);
        let overlap = slots > 1;
        println!("note: {why}");
        // The native pass's runner, made once by the first native step (`pass2::prepare`); `Err` once it failed. The
        // native pass's lock of this tree (`pass2::lock`), taken with the runner and held to the end of the run.
        let runner: std::sync::Mutex<Option<Result<String, ()>>> = std::sync::Mutex::new(None);
        let native_lock = std::sync::Mutex::new(None);
        let mut steps: Vec<RunStep<'_>> = Vec::new();
        let built = products.then(|| {
            // `cargo xtask so` is `cargo run -p xtask -- so`: beside another step it would wait for the `target/debug`
            // build lock that `cargo test` holds while it compiles the tests. This process is that fresh xtask binary,
            // so the products build runs it directly (`/proc/self/exe`: the image this process runs, even while cargo
            // replaces `target/debug/xtask`).
            let mut cmd = Command::new(if overlap { "/proc/self/exe" } else { cargo.as_str() });
            cmd.args(if overlap { &["so"][..] } else { &["xtask", "so"][..] });
            steps.push(RunStep::new("products (cargo xtask so)", cmd, None, false));
            steps.len() - 1
        });
        if sel.xtask_tests {
            let mut xtask = |label: &str, args: &[String], after: Option<usize>| steps.push(xtask_test_step(&cargo, label, args, after));
            if let Some(p) = built {
                // GATE-BOUNDED-PARALLEL (D-X.142, records/decisions/D-X/D-X.142.toml): the xtask tests that run no
                // products go beside the products build; the targets that run products go after it.
                // AFFECTED-LAYOUT-ROWS-2: so do the unit tests that read products.
                let (beside, after, units) = xtask_test_split(root);
                xtask(XTASK_BESIDE_LABEL, &beside, None);
                if !after.is_empty() {
                    xtask("xtask tests on the fresh products", &after, Some(p));
                }
                if !units.is_empty() {
                    xtask("xtask unit tests on the fresh products", &units, Some(p));
                }
            } else {
                xtask("xtask unit tests", &["test", "-p", "xtask"].map(String::from), None);
            }
        } else if sel.xtask_narrowed() {
            // XTASK-RECORD-READERS: the record readers only; a part that may read products runs after their build.
            let (units_need, itests_need) = narrowed_products(root, sel);
            let r = &sel.xtask_readers;
            if !r.units.is_empty() {
                let mut args: Vec<String> = ["test", "-p", "xtask", "--bins", "--"].map(String::from).to_vec();
                args.extend(r.units.keys().cloned());
                steps.push(xtask_test_step(&cargo, XTASK_READERS_LABEL, &args, built.filter(|_| units_need)));
            }
            if !r.itests.is_empty() {
                let mut args: Vec<String> = ["test", "-p", "xtask"].map(String::from).to_vec();
                args.extend(r.itests.keys().flat_map(|t| ["--test".to_string(), t.clone()]));
                steps.push(xtask_test_step(&cargo, "xtask integration tests that read the changed files", &args, built.filter(|_| itests_need)));
            }
        }
        let nextest = crate::nextest::available(&cargo);
        let grouped = test_group_binaries(&read(&root.join(".config/nextest.toml")));
        for (c, ts) in &per {
            // One crate's steps run one after the other, in today's order: the same tests in two passes at once could
            // meet in the files they write. Different crates' steps may run side by side.
            let mut prev: Option<usize> = None;
            for pass in 0..3 {
                if pass > 0 && !second(c, ts) {
                    continue;
                }
                // A pass left with no target and no unit tests is not run (no `--test` would run all).
                let ts = pass_targets(pass, c, ts);
                let lib = sel.libs.contains_key(*c) && (pass < 2 || crate::nextest::interposed(c, ""));
                if pass > 0 && ts.is_empty() && !lib {
                    continue;
                }
                // The first pass: what runs no products (`first_pass_split`) goes beside the products build, the
                // products targets after it, as a step of their own. Without the overlap, one step as before.
                let mut parts = vec![(ts.clone(), lib, built.is_some() && pass > 0, "")];
                if pass == 0 && built.is_some() {
                    let (early, early_lib, late, late_lib) = first_pass_split(repo, root, c, &ts, lib);
                    let late_runs = !late.is_empty() || late_lib;
                    parts = if !overlap || (late_runs && early.is_empty() && !early_lib) {
                        vec![(ts.clone(), lib, late_runs, "")]
                    } else if !late_runs {
                        vec![(early, early_lib, false, "")]
                    } else {
                        vec![(early, early_lib, false, ""), (late, late_lib, true, " (products targets)")]
                    };
                }
                for (ts, lib, needs_products, part) in parts {
                    let mut selection = vec!["-p".to_string(), c.to_string()];
                    if lib {
                        selection.push(unit_tests_flag(repo, c).to_string());
                    }
                    // PRODUCTS-AREA-BINARIES: a module of an area binary is built as its area, once, and kept by name.
                    let (bins, keep) = crate::products_area::cargo_selection(c, &ts);
                    selection.extend(bins);
                    // Through nextest when the gate's `xtask test` uses it (`nextest.rs`): the same
                    // runner and serial groups, and the summary lines of a `cargo test` log.
                    let mut cmd = Command::new(&cargo);
                    crate::nextest::poison(&mut cmd);
                    if nextest {
                        cmd.args(["xtask", "nextest"]);
                    } else {
                        cmd.arg("test");
                    }
                    cmd.args(&selection);
                    if pass == 2 {
                        cmd.args(["--features", crate::nextest::INTERPOSED_FEATURES]);
                    }
                    cmd.args(with_modules(pass_filter(pass, nextest, c, &ts), nextest, keep.as_deref()));
                    let label = format!("test -p {c}{}{part}", match pass {
                        0 => "",
                        1 => " (native)",
                        _ => " (exports interposed)",
                    });
                    let mut s = RunStep::new(&label, cmd, Some(c), true);
                    s.tests = true;
                    s.group = in_test_group(grouped.as_ref(), c, lib, &ts);
                    s.after.extend(prev);
                    s.after.extend(built.filter(|_| needs_products));
                    if pass == 1 {
                        let (runner, native_lock, cargo, c) = (&runner, &native_lock, &cargo, c.to_string());
                        s.prep = Some(Box::new(move |log: &Path, cmd: &mut Command, out: &mut dyn std::io::Write| {
                            let made = runner
                                .lock()
                                .unwrap_or_else(std::sync::PoisonError::into_inner)
                                .get_or_insert_with(|| {
                                    let made = crate::pass2::lock(root).and_then(|held| {
                                        *native_lock.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(held);
                                        crate::pass2::prepare(root)
                                    });
                                    let value = made.as_ref().ok().cloned();
                                    check_into(log, "native pass set-up (prefixed loader, lib/, runner)", made.map(|_| ()), out).ok().and(value).ok_or(())
                                })
                                .clone();
                            let Ok(r) = made else { return false };
                            if check_into(log, &format!("native copies of -p {c}"), crate::pass2::patch_listed(cargo, root, &selection).map(|_| ()), out).is_err() {
                                return false;
                            }
                            cmd.env(if nextest { crate::pass2::RUNNER_VIA } else { crate::pass2::RUNNER_VAR }, r).env(crate::pass2::PASS_VAR.0, crate::pass2::PASS_VAR.1);
                            true
                        }));
                    }
                    steps.push(s);
                    prev = Some(steps.len() - 1);
                }
            }
        }
        for (label, outcome, skip_ok) in run_steps(root, &log, steps, slots, cpus) {
            match outcome {
                Outcome::Ok => {}
                Outcome::Skipped if skip_ok => skipped.push(label),
                _ => ok = false,
            }
        }
        for id in sel.test_sets.keys() {
            let Some(r) = crate::coverage::by_id(id) else { continue };
            let label = format!("test set {id}");
            match r.command(root, &cargo) {
                Err(e) => {
                    log_step_failed(&log, &label, &e);
                    ok = false;
                }
                Ok(mut cmd) => match step_out(root, &log, &label, &mut cmd, Some(r.krate), &mut std::io::stdout()) {
                    Outcome::Ok => {}
                    Outcome::Skipped => skipped.push(label),
                    Outcome::Failed => ok = false,
                },
            }
        }
        if !sel.conf.is_empty() {
            let (passed, report) = run_conformance(root, &log, &sel.conf.keys().map(String::as_str).collect::<Vec<_>>());
            print!("{report}");
            ok &= passed;
        }
        for c in &sel.xtask_cmds {
            // A command may carry its flags (`math-gen --check`).
            ok &= step(root, &log, &format!("cargo xtask {c}"), Command::new(&cargo).arg("xtask").args(c.split_whitespace()));
        }
        for s in sel.scripts.keys() {
            ok &= step(root, &log, &format!("validation self-test {s}"), Command::new("bash").arg(s));
        }
    }
    println!("--- summary ({}), log {}", format_args!("{:.0}s", started.elapsed().as_secs_f64()), log.display());
    let text = read(&log);
    print!("{}", summary(&text));
    println!("SKIPPED lines: {} (tests that skipped part of their checks because a tool or capability was absent; they tested less)", count_skips(&text));
    print!("{}", near_edge_report(&text));
    if !skipped.is_empty() {
        println!("skipped (no test matched the selection; counted apart, not a failure): {} - {}", skipped.len(), skipped.join("; "));
    }
    println!("affected: {}{}", if ok { "ok" } else { "FAILED" }, if sel.only { " (ONLY mode: named binaries, NOT A GATE)" } else { "" });
    if !ok {
        // D-X.23: test builds carry no DWARF; panics still name file:line (core::panic::Location).
        println!("hint: for a debugger or source-level backtrace, rerun the red test with debuginfo: CARGO_PROFILE_DEV_DEBUG=full cargo xtask affected --only <target> --run");
    }
    let _ = repo;
    if ok { Ok(()) } else { Err("a selected test or check failed".into()) }
}

/// GATE-BOUNDED-PARALLEL: the label of the xtask tests that run no products.
const XTASK_BESIDE_LABEL: &str = "xtask tests that run no products";

/// GATE-BOUNDED-PARALLEL: the memory the products build and the xtask tests take side by side, with headroom. Measured
/// on a Zen 1 host, 60 vCPU, from cold products (`anon` of the gate's cgroup, page cache left out): the xtask tests
/// 0.47 GiB and the products build 1.85 GiB one after the other, 2.32 GiB together; 6 GiB leaves 2.5x headroom and
/// fits the gate's 16 GiB limit. The side-by-side peak is in the record.
const SIDE_BY_SIDE_BYTES: u64 = 6 << 30;

/// The two `cargo test -p xtask` commands of a run that builds the products (GATE-BOUNDED-PARALLEL): the unit tests
/// (`--bins`) with every integration target that runs no products, and the integration targets that do
/// ([`names_products`], the rule that decides whether a selection builds the products at all), which must see the
/// fresh ones. The second is empty when no target runs products. `Repo::load` keeps no xtask targets (the xtask tests
/// run whole), so the targets are listed here by cargo's own rule (`tests/*.rs`, `tests/*/main.rs`; xtask's manifest
/// declares none): a target missed here would not run at all.
/// AFFECTED-LAYOUT-ROWS-2: the unit tests that read products ([`product_unit_tests`]) are skipped by name in the
/// first command and run by the same names in the third (`--bins` only; empty when there are none), so each unit test
/// runs exactly once. A name is a substring filter for libtest; an integration target whose text holds one of the
/// names goes to the second command, which runs unfiltered, so the skip drops none of its tests.
fn xtask_test_split(root: &Path) -> (Vec<String>, Vec<String>, Vec<String>) {
    let units = product_unit_tests(root);
    let mut beside: Vec<String> = ["test", "-p", "xtask", "--bins"].map(String::from).to_vec();
    let mut after: Vec<String> = Vec::new();
    for p in sorted_dir(&root.join("xtask").join("tests")) {
        let (name, text) = if p.is_dir() {
            if !p.join("main.rs").exists() {
                continue;
            }
            let mut all = Vec::new();
            files_under(&p, &["rs"], &mut all);
            (p.file_name(), all.iter().map(|f| read(f)).collect::<Vec<_>>().join("\n"))
        } else if p.extension().is_some_and(|e| e == "rs") {
            (p.file_stem(), read(&p))
        } else {
            continue;
        };
        let runs_products = names_products(&text) || units.iter().any(|u| text.contains(u.as_str()));
        let into = if runs_products { &mut after } else { &mut beside };
        into.extend(["--test".to_string(), name.and_then(|s| s.to_str()).unwrap_or_default().to_string()]);
    }
    if !after.is_empty() {
        after.splice(0..0, ["test", "-p", "xtask"].map(String::from));
    }
    let mut units_after = Vec::new();
    if !units.is_empty() {
        beside.push("--".into());
        for u in &units {
            beside.extend(["--skip".to_string(), u.clone()]);
        }
        units_after.extend(["test", "-p", "xtask", "--bins", "--"].map(String::from));
        units_after.extend(units);
    }
    (beside, after, units_after)
}

/// PLANTS-PRODUCTS-ONCE: may the unit tests of package `krate` that libtest's `filters` select (none: all; `exact`:
/// whole paths) read the products, by the rules the gate orders its steps with? xtask: a test of
/// [`product_unit_tests`] may be selected ([`filter_may_select`]). Another package: a source under its `src/` names
/// them ([`first_pass_split`]'s rule). An unknown or unnamed package: may.
pub fn unit_tests_may_read_products(root: &Path, repo: &Repo, krate: Option<&str>, filters: &[String], exact: bool) -> bool {
    match krate {
        Some("xtask") => product_unit_tests_at(root).iter().any(|(segs, name)| filters.is_empty() || filters.iter().any(|f| filter_may_select(f, segs, name, exact))),
        Some(c) => repo.crates.iter().find(|k| k.name == c).is_none_or(|k| {
            let mut all = Vec::new();
            files_under(&root.join(&k.dir).join("src"), &["rs"], &mut all);
            all.is_empty() || all.iter().any(|f| names_products(&read(f)))
        }),
        None => true,
    }
}

/// AFFECTED-LAYOUT-ROWS-2: the names of the xtask unit tests (functions under `xtask/src` with the test attribute)
/// that may read products: the text from one test attribute to the next (or the file's end, so a helper after the
/// last test counts for it) joins a products path (a `join` of `target/niji…` or of `niji`; this doc spells neither
/// as code, since the scan reads this file too). Beside the products build such a test sees
/// a half-written set (the manifest lint test saw `libc.so.6` and no locale sources). A test that reaches the
/// products only through a helper elsewhere is not seen; the rule reads text, like [`names_products`].
fn product_unit_tests(root: &Path) -> Vec<String> {
    let names: BTreeSet<String> = product_unit_tests_at(root).into_iter().map(|(_, name)| name).collect();
    names.into_iter().collect()
}

/// [`product_unit_tests`] with, for each test, the module names its libtest path may hold (PLANTS-PRODUCTS-ONCE): its
/// file's path under `xtask/src` (without `.rs`; `main`, `lib` and `mod` name no module) and every identifier after a
/// `mod ` in the file (its inline modules, such as `tests`).
fn product_unit_tests_at(root: &Path) -> Vec<(Vec<String>, String)> {
    let src = root.join("xtask").join("src");
    let mut files = Vec::new();
    files_under(&src, &["rs"], &mut files);
    files.sort();
    let ident = |s: &str| -> String { s.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect() };
    let mut out = Vec::new();
    for f in files {
        let text = read(&f);
        let mut segs: Vec<String> = f.strip_prefix(&src).unwrap_or(&f).with_extension("").components().filter_map(|c| c.as_os_str().to_str()).map(String::from).collect();
        if segs.last().is_some_and(|s| ["main", "lib", "mod"].contains(&s.as_str())) {
            segs.pop();
        }
        segs.extend(text.split("mod ").skip(1).map(ident).filter(|s| !s.is_empty()));
        for seg in text.split("#[test]").skip(1) {
            let Some(at) = seg.find("fn ") else { continue };
            let name = ident(&seg[at + 3..]);
            if !name.is_empty() && (seg.contains("join(\"target/niji") || seg.contains("join(\"niji\")")) {
                out.push((segs.clone(), name));
            }
        }
    }
    out
}

/// PLANTS-PRODUCTS-ONCE: whether libtest's name filter `f` may select a test called `name` whose path's module names are
/// all among `segs`. libtest selects a test whose whole path (`a::tests::name`) contains `f`, or with `--exact` equals
/// it; the order of the modules and which of `segs` the path holds are not known here, so this over-approximates: a
/// filter without `::` lies within one name; one with `::` starts in a name's tail, ends in a name's head and has
/// whole names between; a stray `:` may match anywhere.
pub(crate) fn filter_may_select(f: &str, segs: &[String], name: &str, exact: bool) -> bool {
    let pieces: Vec<&str> = f.split("::").collect();
    if pieces.iter().any(|p| p.contains(':')) {
        return true;
    }
    let names = || segs.iter().map(String::as_str).chain(std::iter::once(name));
    let (first, last) = (pieces[0], pieces[pieces.len() - 1]);
    let middle = if pieces.len() > 2 { &pieces[1..pieces.len() - 1] } else { &[][..] };
    if exact {
        return last == name && pieces[..pieces.len() - 1].iter().all(|p| segs.iter().any(|s| s == p));
    }
    if pieces.len() == 1 {
        return names().any(|s| s.contains(first));
    }
    names().any(|s| s.ends_with(first)) && names().any(|s| s.starts_with(last)) && middle.iter().all(|p| names().any(|s| s == *p))
}

/// The memory this process may use (bytes): the smallest `memory.max` of its cgroup (v2) and the cgroups above it, and
/// the host's `MemTotal`; `None` when neither can be read.
fn memory_room() -> Option<u64> {
    let read = |p: &str| fs::read_to_string(p).ok();
    let limit = read("/proc/self/cgroup").and_then(|c| cgroup_limit(&c, &read));
    let total = read("/proc/meminfo").and_then(|m| m.lines().find_map(|l| l.strip_prefix("MemTotal:")).and_then(|v| v.trim().strip_suffix("kB")).and_then(|v| v.trim().parse::<u64>().ok())).map(|k| k * 1024);
    match (limit, total) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    }
}

/// The smallest `memory.max` on the path of the cgroup v2 line `0::<path>` of `/proc/self/cgroup`, read through `read`
/// (`max`, a missing file or another hierarchy: no limit there).
fn cgroup_limit(proc_self_cgroup: &str, read: &dyn Fn(&str) -> Option<String>) -> Option<u64> {
    const ROOT: &str = "/sys/fs/cgroup";
    let path = proc_self_cgroup.lines().find_map(|l| l.strip_prefix("0::"))?.trim().trim_end_matches('/');
    if !path.is_empty() && !path.starts_with('/') {
        return None;
    }
    let mut dir = format!("{ROOT}{path}");
    let mut min: Option<u64> = None;
    loop {
        if let Some(v) = read(&format!("{dir}/memory.max")).and_then(|s| s.trim().parse::<u64>().ok()) {
            min = Some(min.map_or(v, |m| m.min(v)));
        }
        if dir.len() <= ROOT.len() {
            return min;
        }
        dir.truncate(dir.rfind('/').unwrap_or(0));
    }
}

/// AFFECTED-LAYOUT-ROWS-2: the memory one step of a bounded run takes, with headroom: half of
/// [`SIDE_BY_SIDE_BYTES`] (the products build, the largest step measured, 1.85 GiB from cold products).
const STEP_BYTES: u64 = SIDE_BY_SIDE_BYTES / 2;

/// AFFECTED-LAYOUT-ROWS-2: the free CPUs a step beside others needs: the CI slot (12 CPUs) the gate's test
/// threads were measured on (GATE-TEST-THREADS, `nextest::test_threads`).
const STEP_CPUS: usize = 12;

/// AFFECTED-LAYOUT-ROWS-2: the directory (under `target/`) of each step's own log in a bounded run; each log is
/// appended to the run's log when the step's turn comes, and kept.
const STEP_LOGS: &str = "affected-steps";

/// How many steps of a run go at a time (GATE-BOUNDED-PARALLEL, AFFECTED-LAYOUT-ROWS-2), and why, for the run's
/// note: one when `room` (bytes) is below [`SIDE_BY_SIDE_BYTES`] or unknown; else as many [`STEP_BYTES`] as fit
/// in `room`, and no more than one per [`STEP_CPUS`] free CPUs, but at least two (the products build beside the
/// xtask tests, as before). Free: the run's own `cpus` (its affinity or quota), at most the `host`'s free CPUs
/// ([`host_free_cpus`]: online CPUs minus the one-minute load, which counts the whole host; unknown: none free).
fn step_slots(room: Option<u64>, cpus: usize, host: Option<usize>) -> (usize, String) {
    let gib = |b: u64| format!("{:.1} GiB", b as f64 / (1u64 << 30) as f64);
    match room {
        Some(r) if r >= SIDE_BY_SIDE_BYTES => {
            let free = host.map_or(0, |h| h.min(cpus));
            let n = ((r / STEP_BYTES) as usize).min((free / STEP_CPUS).max(2));
            (n, format!("up to {n} steps at a time ({} of memory, {} a step; {free} of the run's {cpus} CPUs free on the host, {STEP_CPUS} a step, at least two)", gib(r), gib(STEP_BYTES)))
        }
        Some(r) => (1, format!("one step at a time ({} of memory, two side by side need {})", gib(r), gib(SIDE_BY_SIDE_BYTES))),
        None => (1, "one step at a time (the memory limit cannot be read)".into()),
    }
}

/// The host's CPUs not taken by its load: the `cpuN` lines of `/proc/stat` text `stat` (online CPUs) minus the
/// one-minute load average of `/proc/loadavg` text `loadavg`, rounded up. `None` when either cannot be read.
fn host_free_cpus(stat: &str, loadavg: &str) -> Option<usize> {
    let online = stat.lines().filter(|l| l.strip_prefix("cpu").is_some_and(|n| n.starts_with(|c: char| c.is_ascii_digit()))).count();
    let load: f64 = loadavg.split_whitespace().next()?.parse().ok()?;
    (online > 0 && load.is_finite()).then(|| online.saturating_sub(load.max(0.0).ceil() as usize))
}

/// The binaries of the nextest test groups (`.config/nextest.toml` text `config`): the names of every
/// `binary(=<name>)` of an override with a `test-group`, and `<package>::<binary>` of every `binary_id(<package>::<binary>)`
/// (an area binary of niji-products, whole). `None` when a grouped override's filter is anything else (a `test(...)`, a
/// pattern, an `&`): then no test step may run beside another test step that could hold a group.
fn test_group_binaries(config: &str) -> Option<BTreeSet<String>> {
    let mut names = BTreeSet::new();
    for block in config.split("[[").skip(1) {
        if !block.lines().any(|l| l.trim_start().starts_with("test-group")) {
            continue;
        }
        // The `filter = ...` key at the start of a line (a comment may name the word).
        let at = block.match_indices("filter").map(|(i, _)| i).find(|&i| i == 0 || block[..i].ends_with('\n'))?;
        let filter = block[at + "filter".len()..].trim_start().strip_prefix('=')?.trim_start();
        let (q, rest) = if let Some(r) = filter.strip_prefix("\"\"\"") { ("\"\"\"", r) } else { ("\"", filter.strip_prefix('"')?) };
        for part in rest.split_once(q)?.0.split('|') {
            let part = part.trim();
            let name = match part.strip_prefix("binary_id(") {
                Some(id) => id.strip_suffix(')')?,
                None => part.strip_prefix("binary(=")?.strip_suffix(')')?,
            };
            let plain = |n: &str| !n.is_empty() && n.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-');
            let ok = match name.split_once("::") {
                Some((p, b)) => part.starts_with("binary_id(") && plain(p) && plain(b),
                None => part.starts_with("binary(=") && plain(name),
            };
            if !ok {
                return None;
            }
            names.insert(name.to_string());
        }
    }
    Some(names)
}

/// Whether a step of crate `c` (its unit tests when `lib`, its targets `ts`) runs a binary of a test group
/// (`grouped`, [`test_group_binaries`]; `None`: any test step may). A target is in it by its binary's name or its
/// `<package>::<binary>` (a module of an area binary: the area's).
fn in_test_group(grouped: Option<&BTreeSet<String>>, c: &str, lib: bool, ts: &[&str]) -> bool {
    grouped.is_none_or(|g| {
        (lib && g.contains(&c.replace('-', "_")))
            || ts.iter().any(|t| {
                let l = crate::products_area::locate(c, t);
                g.contains(&l.binary) || g.contains(&format!("{}::{}", l.package, l.binary))
            })
    })
}

/// Crate `c`'s first-pass selection (targets `ts`, its unit tests when `lib`) split by what may run before the
/// products are built: `(targets, unit tests)` that run no products, then those that may. A target runs none when
/// the repository knows it and it does not name them (`Target::products`, the rule that builds the products for
/// it); the unit tests when no source under the crate's `src/` names them ([`names_products`]). Unknown: may.
fn first_pass_split<'a>(repo: &Repo, root: &Path, c: &str, ts: &[&'a str], lib: bool) -> (Vec<&'a str>, bool, Vec<&'a str>, bool) {
    let (early, late): (Vec<&str>, Vec<&str>) = ts.iter().partition(|t| repo.targets.iter().any(|x| x.krate == c && x.name == **t && !x.products));
    let lib_early = lib
        && repo.crates.iter().find(|k| k.name == c).is_some_and(|k| {
            let mut all = Vec::new();
            files_under(&root.join(&k.dir).join("src"), &["rs"], &mut all);
            !all.is_empty() && !all.iter().any(|f| names_products(&read(f)))
        });
    (early, lib_early, late, lib && !lib_early)
}

/// A step of a bounded run ([`run_steps`]).
struct RunStep<'a> {
    label: String,
    cmd: Command,
    /// The test crate (`step_out`: its failures are named by it, and a "no tests to run" step is skipped).
    krate: Option<String>,
    /// A skipped step is counted apart (the crates' passes); otherwise it is a failure (the xtask tests).
    skip_ok: bool,
    /// The earlier steps (indices) that must have ended before this one starts.
    after: Vec<usize>,
    /// It runs a binary of a nextest test group: two such steps never run at once (a group orders its tests
    /// within one nextest run only).
    group: bool,
    /// It runs tests: beside other steps it gets its share of the test threads ([`share_test_threads`]).
    tests: bool,
    /// Run first, in the step's turn, with the step's log and console: false = the step failed (and was logged).
    prep: Option<Prep<'a>>,
}

type Prep<'a> = Box<dyn FnOnce(&Path, &mut Command, &mut dyn std::io::Write) -> bool + Send + 'a>;

impl RunStep<'_> {
    fn new(label: &str, cmd: Command, krate: Option<&str>, skip_ok: bool) -> Self {
        RunStep { label: label.to_string(), cmd, krate: krate.map(String::from), skip_ok, after: Vec::new(), group: false, tests: false, prep: None }
    }
}

/// A step running `cargo <args>` over the xtask tests, after the step `after` (the products build) when given.
/// TRANSCRIPTS-SKIP-NO-ICONV (D-X.197): a step after the products build carries [`crate::nextest::PRODUCTS_BUILT`],
/// so an xtask test that finds a product missing fails rather than skips; any other step has it removed (it may run
/// beside the build, on a half-written set).
fn xtask_test_step<'a>(cargo: &str, label: &str, args: &[String], after: Option<usize>) -> RunStep<'a> {
    let mut cmd = Command::new(cargo);
    cmd.args(args);
    let built = crate::nextest::PRODUCTS_BUILT;
    if after.is_some() {
        cmd.env(built.0, built.1);
    } else {
        cmd.env_remove(built.0);
    }
    let mut s = RunStep::new(label, cmd, Some("xtask"), false);
    s.tests = true;
    s.after.extend(after);
    s
}

/// Like [`check_logged`], the console line written to `out`.
fn check_into(log: &Path, label: &str, r: Result<(), String>, out: &mut dyn std::io::Write) -> Result<(), ()> {
    match r {
        Ok(()) => {
            let _ = writeln!(out, "  ok    {label}");
            Ok(())
        }
        Err(e) => {
            let _ = writeln!(out, "  FAIL  {label}: {e}");
            log_step_failed(log, label, &e);
            Err(())
        }
    }
}

fn run_one(root: &Path, log: &Path, s: &mut RunStep<'_>, out: &mut dyn std::io::Write) -> Outcome {
    if let Some(prep) = s.prep.take()
        && !prep(log, &mut s.cmd, out) {
            return Outcome::Failed;
        }
    step_out(root, log, &s.label, &mut s.cmd, s.krate.as_deref(), out)
}

/// The test threads of a step that runs beside others (`k` steps at once, more than one): its share of the `cpus`,
/// for nextest (`NEXTEST_TEST_THREADS`, [`crate::nextest::test_threads`] of the share) and `cargo test`
/// (`RUST_TEST_THREADS`), so the run's tests together take no more threads than one step alone. A count the
/// caller set is kept.
fn share_test_threads(cmd: &mut Command, cpus: usize, k: usize) {
    if k <= 1 {
        return;
    }
    let share = (cpus / k).max(1);
    for (var, n) in [("NEXTEST_TEST_THREADS", crate::nextest::test_threads(share)), ("RUST_TEST_THREADS", share)] {
        if std::env::var_os(var).is_none() {
            cmd.env(var, n.to_string());
        }
    }
}

/// Whether step `i` of `waiting` may start now: not started, every step it needs ended, and no test-group step
/// running when it is one.
fn may_start(waiting: &[Option<RunStep<'_>>], ended: &[bool], group_running: bool, i: usize) -> bool {
    waiting[i].as_ref().is_some_and(|s| s.after.iter().all(|&d| d < i && ended[d]) && !(s.group && group_running))
}

/// AFFECTED-LAYOUT-ROWS-2: run `steps` (each after the steps it names), up to `slots` at a time; returns each step's
/// label, outcome and `skip_ok`, in order. One slot: one after the other, into `log` and the console as they run.
/// More: each step writes its own log (`target/affected-steps/<n>.log`) and console text; when a step and every
/// step before it have ended, its console text is printed and its log appended to `log`, so the run reads as
/// one after the other, each step whole, with its own time. A step that names a later step (never built so) fails.
fn run_steps(root: &Path, log: &Path, steps: Vec<RunStep<'_>>, slots: usize, cpus: usize) -> Vec<(String, Outcome, bool)> {
    use std::io::Write;
    let meta: Vec<(String, bool)> = steps.iter().map(|s| (s.label.clone(), s.skip_ok)).collect();
    let n = steps.len();
    let mut outcomes = vec![Outcome::Failed; n];
    if slots <= 1 {
        for (i, mut s) in steps.into_iter().enumerate() {
            outcomes[i] = run_one(root, log, &mut s, &mut std::io::stdout());
        }
    } else {
        let dir = root.join("target").join(STEP_LOGS);
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::create_dir_all(&dir);
        let side = |i: usize| dir.join(format!("{i:03}.log"));
        let mut waiting: Vec<Option<RunStep<'_>>> = steps.into_iter().map(Some).collect();
        let mut ended = vec![false; n];
        let mut consoles: Vec<Vec<u8>> = vec![Vec::new(); n];
        let (mut running, mut group_running, mut shown) = (0usize, false, 0usize);
        std::thread::scope(|sc| {
            let (tx, rx) = std::sync::mpsc::channel::<(usize, Outcome, Vec<u8>, bool)>();
            while shown < n {
                for i in 0..n {
                    if running >= slots {
                        break;
                    }
                    if !may_start(&waiting, &ended, group_running, i) {
                        continue;
                    }
                    let now = running + (i..n).filter(|&j| may_start(&waiting, &ended, group_running, j)).count();
                    let Some(mut s) = waiting[i].take() else { continue };
                    if s.tests {
                        share_test_threads(&mut s.cmd, cpus, slots.min(now));
                    }
                    running += 1;
                    group_running |= s.group;
                    let (tx, own) = (tx.clone(), side(i));
                    sc.spawn(move || {
                        let mut console = Vec::new();
                        let o = run_one(root, &own, &mut s, &mut console);
                        let _ = tx.send((i, o, console, s.group));
                    });
                }
                if running == 0 {
                    // Nothing runs and nothing may start: the steps left wait for one that cannot end first.
                    for (i, w) in waiting.iter_mut().enumerate() {
                        if let Some(s) = w.take() {
                            log_step_failed(&side(i), &s.label, "it waits for a step that does not come before it");
                            let _ = writeln!(&mut consoles[i], "  FAIL  {}: it waits for a step that does not come before it", s.label);
                            ended[i] = true;
                        }
                    }
                } else if let Ok((i, o, console, g)) = rx.recv() {
                    running -= 1;
                    group_running &= !g;
                    ended[i] = true;
                    outcomes[i] = o;
                    consoles[i] = console;
                }
                while shown < n && ended[shown] {
                    print!("{}", String::from_utf8_lossy(&consoles[shown]));
                    let appended = fs::read(side(shown)).and_then(|b| fs::OpenOptions::new().create(true).append(true).open(log)?.write_all(&b));
                    if let Err(e) = appended {
                        println!("        cannot append {} to {}: {e}", side(shown).display(), log.display());
                        log_step_failed(log, &meta[shown].0, &format!("its log {} was not appended: {e}", side(shown).display()));
                        outcomes[shown] = Outcome::Failed;
                    }
                    shown += 1;
                }
            }
        });
    }
    meta.into_iter().zip(outcomes).map(|((label, skip_ok), o)| (label, o, skip_ok)).collect()
}

/// Whether the selection runs on built products (`cargo xtask so` first): a conformance program, a products test, or
/// an xtask command that reads the products (`symgap`, `layout-check`, an example step).
/// Whether crate `c`'s selected targets `ts` (and unit tests) run again in the native and interposed passes:
/// `interpose` (a change in mem, rt, kernel, abi or boundary, or `--with-exports`) for every crate that links the
/// boundary; niji-boundary's always (AFFECTED-COVERAGE: its code is the products' code, so whatever selects its tests
/// reaches the products, and a test bug that showed only in a libniji process sat on next unseen by the direct tier);
/// niji's clause tests always (FREE-POISON-TESTS-2: their caller-owned blocks meet a poisoning heap only there).
fn second_pass(interpose: bool, c: &str, ts: &[&str]) -> bool {
    let selftest = ["niji", "niji-boundary", "niji-rt", "niji-math"];
    (interpose || c == "niji-boundary" || (c == "niji" && ts.iter().any(|t| t.ends_with("_clauses")))) && selftest.contains(&c)
}

/// The selected test targets `ts` of crate `c` that pass `pass` runs (0: the first, 1: native, 2: exports
/// interposed): the pure-Rust sweeps (`nextest::PASS0_ONLY`, #889) and the products targets but
/// `nextest::PASS2_PRODUCTS` (D-X.161) run in the first pass only; the interposed pass runs the suite's targets only.
fn pass_targets<'a>(pass: usize, c: &str, ts: &[&'a str]) -> Vec<&'a str> {
    ts.iter().copied().filter(|t| pass == 0 || !crate::nextest::first_pass_only(c, t)).filter(|t| pass < 2 || crate::nextest::interposed(c, t)).collect()
}

/// The nextest filter of pass `pass` over crate `c`'s targets `ts`: the native pass leaves out the
/// later shards of `nextest::PASS2_SHARD0` (D-X.167), as the gate's second pass does; the other
/// passes, and a run without nextest (`cargo test` takes no filterset), run every test.
fn pass_filter(pass: usize, nextest: bool, c: &str, ts: &[&str]) -> Vec<String> {
    if pass == 1 && nextest {
        crate::nextest::later_shards_filter(c, ts)
    } else {
        Vec::new()
    }
}

/// PRODUCTS-AREA-BINARIES: a step's filter arguments `filter` (`pass_filter`) narrowed to the area modules `keep`
/// (`products_area::cargo_selection`): one `-E` (nextest ORs several), or for `cargo test` the module prefixes as
/// libtest filters (which it ORs). `None`: unchanged.
fn with_modules(filter: Vec<String>, nextest: bool, keep: Option<&[String]>) -> Vec<String> {
    let Some(keep) = keep else { return filter };
    let mods = crate::products_area::modules_filter(keep);
    match (nextest, filter.as_slice()) {
        (true, [e, expr]) if e == "-E" => vec!["-E".to_string(), format!("({expr}) & ({mods})")],
        (true, []) => vec!["-E".to_string(), mods],
        (true, _) => filter,
        (false, _) => std::iter::once("--".to_string()).chain(keep.iter().map(|m| format!("{m}::"))).collect(),
    }
}

/// Whether a run builds the products: the selection needs them ([`needs_products`]), a selected crate runs its native
/// pass (`second`), or the selection runs the xtask tests and an xtask target runs products ([`xtask_test_split`]).
/// AFFECTED-LAYOUT-ROWS: an xtask-only change ran `xtask/tests/transcripts.rs` without them; on a role whose products
/// were cleared, its programs' loader was gone and every transcript failed with ENOENT (the AFFECTED-COVERAGE gap).
fn builds_products(root: &Path, repo: &Repo, sel: &Selection, second: bool) -> bool {
    needs_products(repo, sel) || second || (sel.xtask_tests && !xtask_test_split(root).1.is_empty()) || {
        let (u, i) = narrowed_products(root, sel);
        u || i
    }
}

/// XTASK-RECORD-READERS: the label of the narrowed unit-test step (the step-time reports group by label).
const XTASK_READERS_LABEL: &str = "xtask unit tests that read the changed files";

/// XTASK-RECORD-READERS: whether the narrowed xtask tests may read products: (the unit-test filters may select a
/// test of [`product_unit_tests_at`], a selected integration target runs products ([`xtask_test_split`])).
fn narrowed_products(root: &Path, sel: &Selection) -> (bool, bool) {
    if !sel.xtask_narrowed() {
        return (false, false);
    }
    let r = &sel.xtask_readers;
    let units = !r.units.is_empty() && product_unit_tests_at(root).iter().any(|(segs, name)| r.units.keys().any(|f| filter_may_select(f, segs, name, false)));
    let after = xtask_test_split(root).1;
    let itests = r.itests.keys().any(|t| after.iter().any(|a| a == t));
    (units, itests)
}

fn needs_products(repo: &Repo, sel: &Selection) -> bool {
    !sel.conf.is_empty() || sel.example_steps || sel.xtask_cmds.contains("symgap") || sel.xtask_cmds.contains(LAYOUT_CHECK) || repo.targets.iter().any(|t| t.products && sel.tests.contains_key(&(t.krate.clone(), t.name.clone())))
}

/// The cargo target flag that runs a package's unit tests: `--lib`, or `--bins` for a bin-only package (xtask, which
/// a change to a crate it depends on reaches through `wide`), where `--lib` stops the build at once ("no library
/// targets found in package") and the gate went red without running a test (XTASK-AFFECTED-XTASK-TESTS, D-X.41).
/// An unknown package keeps `--lib`.
fn unit_tests_flag(repo: &Repo, krate: &str) -> &'static str {
    if repo.crates.iter().any(|c| c.name == krate && !c.lib) { "--bins" } else { "--lib" }
}

/// A failed test as the gate names it (XTASK-AFFECTED-REVERSE): the text of a `FAILED: <id>` line of the summary
/// (`summary`, `failed_tests`: `crate::target name` for a test target, `crate name` for unit tests, `xtask::bin/xtask
/// name` or `xtask::<target> name` for xtask), or a conformance program (`conformance:<program>`, the `--only` form, or
/// a whole `conformance FAILED: <program>: <why>` line of `conformance_failures`). A leading `FAILED: ` is ignored.
#[derive(Debug, Clone, PartialEq, Eq)]
enum FailedId {
    Xtask,
    Target(String, String),
    Lib(String),
    Conf(String),
}

impl FailedId {
    fn parse(id: &str) -> FailedId {
        let id = id.trim();
        let id = id.strip_prefix("FAILED: ").unwrap_or(id);
        if let Some(rest) = id.strip_prefix("conformance FAILED: ").or_else(|| id.strip_prefix("conformance:")) {
            return FailedId::Conf(rest.split(':').next().unwrap_or_default().trim().to_string());
        }
        let bin = id.split_whitespace().next().unwrap_or_default();
        if bin.starts_with("xtask") {
            return FailedId::Xtask;
        }
        match bin.split_once("::") {
            // PRODUCTS-AREA-BINARIES: a test of an area binary belongs to its module's test set.
            Some((c, t)) => match crate::products_area::set_of_test(c, t, id.split_whitespace().nth(1).unwrap_or_default()) {
                Some((c, t)) => FailedId::Target(c, t),
                None => FailedId::Target(c.to_string(), t.to_string()),
            },
            None => FailedId::Lib(bin.to_string()),
        }
    }

    /// The `kind` field of the `--reverse` JSON.
    fn kind(&self) -> &'static str {
        match self {
            FailedId::Xtask => "xtask",
            FailedId::Target(..) => "target",
            FailedId::Lib(_) => "lib",
            FailedId::Conf(_) => "conformance",
        }
    }
}

/// Why a selection holds a failed test.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Why {
    /// The selection escalated to FULL (it runs everything): the escalation reasons. Low confidence for attribution.
    Full(Vec<String>),
    /// The selection names the test's binary: the reason recorded with it (the rule that selected it).
    Rule(String),
}

/// THE membership rule of a failed test in a selection, for both directions (XTASK-AFFECTED-REVERSE): `replay` and
/// `--reverse` ask it, and `run_selection` runs exactly these items (`tests` by target, `libs` by `--lib`/`--bins`,
/// `xtask_tests`, `conf`), so a reverse attribution can never disagree with what the forward gate ran.
fn selects(sel: &Selection, failed: &str) -> Option<Why> {
    if !sel.full.is_empty() {
        return Some(Why::Full(sel.full.clone()));
    }
    match FailedId::parse(failed) {
        FailedId::Xtask => (sel.xtask_tests || sel.xtask_narrowed()).then(||Why::Rule(sel.notes.first().cloned().unwrap_or_else(|| "the xtask unit tests".to_string()))),
        FailedId::Target(c, t) => sel.tests.get(&(c, t)).map(|w| Why::Rule(w.clone())),
        FailedId::Lib(c) => sel.libs.get(&c).map(|w| Why::Rule(w.clone())),
        FailedId::Conf(n) => sel.conf.get(&n).map(|w| Why::Rule(w.clone())),
    }
}

/// Is a failed test (see [`FailedId`]) in the selection?
fn covers(sel: &Selection, failed: &str) -> bool {
    selects(sel, failed).is_some()
}

/// One branch's claim on a failed test (`--reverse`).
#[derive(Debug)]
struct Hit {
    branch: String,
    /// Every reason is an escalation to FULL: the branch selects everything, so the claim is low confidence.
    full: bool,
    /// (file, rule, the rule is an escalation to FULL)
    reasons: Vec<(String, String, bool)>,
}

/// The attribution of one failed test (`--reverse`).
#[derive(Debug)]
struct Attribution {
    test: String,
    kind: &'static str,
    hits: Vec<Hit>,
}

/// XTASK-AFFECTED-REVERSE: for each failed test, the branches whose changed files select it in `tier`, through the
/// forward selection itself (`select_tier`, then [`selects`]). A branch that selects the test is explained file by
/// file (each file's own selection; the rules are per file, so the union is the branch's selection); should no single
/// file select it, the reason is the branch's combined selection, under the file name `(the branch's files together)`.
fn reverse(repo: &Repo, failed: &[String], branches: &[(String, Vec<String>)], tier: Tier) -> (Vec<Attribution>, Vec<bool>) {
    // GATE-DEV-NO-FULL: attribution keeps the escalations FULL (a branch the train's FULL gate covers may break any
    // test), whatever a per-fix gate of the tier ran.
    let select_tier = |repo: &Repo, files: &[String], tier: Tier| select_with(repo, files, false, tier, false);
    let combined: Vec<Selection> = branches.iter().map(|(_, files)| select_tier(repo, files, tier)).collect();
    // Per-file selections, computed only for a branch that selects some failed test.
    let mut per_file: Vec<Option<Vec<Selection>>> = branches.iter().map(|_| None).collect();
    let mut out = Vec::new();
    for id in failed {
        let mut hits = Vec::new();
        for (b, (name, files)) in branches.iter().enumerate() {
            let Some(why) = selects(&combined[b], id) else { continue };
            let sels = per_file[b].get_or_insert_with(|| files.iter().map(|f| select_tier(repo, std::slice::from_ref(f), tier)).collect());
            let mut reasons: Vec<(String, String, bool)> = files.iter().zip(sels.iter()).filter_map(|(f, s)| selects(s, id).map(|w| (f.clone(), w))).map(|(f, w)| why_row(f, w)).collect();
            if reasons.is_empty() {
                reasons.push(why_row("(the branch's files together)".to_string(), why));
            }
            let full = reasons.iter().all(|r| r.2);
            hits.push(Hit { branch: name.clone(), full, reasons });
        }
        out.push(Attribution { test: id.clone(), kind: FailedId::parse(id).kind(), hits });
    }
    (out, combined.iter().map(|s| !s.full.is_empty()).collect())
}

fn why_row(file: String, why: Why) -> (String, String, bool) {
    match why {
        Why::Full(r) => (file, format!("FULL: {}", r.join("; ")), true),
        Why::Rule(r) => (file, r, false),
    }
}

/// A JSON string literal.
fn json_str(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

/// The `--reverse` JSON (shape in [`REVERSE_HELP`]), one object, keys in a fixed order.
fn reverse_json(tier: Tier, branches: &[(String, Vec<String>)], branch_full: &[bool], atts: &[Attribution]) -> String {
    let tier = format!("{tier:?}").to_lowercase();
    let bs: Vec<String> = branches.iter().zip(branch_full).map(|((n, f), full)| format!("{{\"name\":{},\"files\":{},\"full\":{full}}}", json_str(n), f.len())).collect();
    let mut fs = Vec::new();
    for a in atts {
        let hs: Vec<String> = a
            .hits
            .iter()
            .map(|h| {
                let rs: Vec<String> = h.reasons.iter().map(|(f, r, full)| format!("{{\"file\":{},\"rule\":{},\"full\":{full}}}", json_str(f), json_str(r))).collect();
                format!("{{\"branch\":{},\"confidence\":\"{}\",\"full\":{},\"reasons\":[{}]}}", json_str(&h.branch), if h.full { "low" } else { "high" }, h.full, rs.join(","))
            })
            .collect();
        fs.push(format!("{{\"test\":{},\"kind\":\"{}\",\"branches\":[{}]}}", json_str(&a.test), a.kind, hs.join(",")));
    }
    let un: Vec<String> = atts.iter().filter(|a| a.hits.is_empty()).map(|a| json_str(&a.test)).collect();
    format!("{{\"version\":1,\"tier\":\"{tier}\",\"branches\":[{}],\"failed\":[{}],\"unattributed\":[{}]}}\n", bs.join(","), fs.join(","), un.join(","))
}

/// The `--reverse` human summary (stderr): one line per failed test.
fn reverse_summary(tier: Tier, branches: &[(String, Vec<String>)], branch_full: &[bool], atts: &[Attribution]) -> String {
    let fulls: Vec<&str> = branches.iter().zip(branch_full).filter(|(_, f)| **f).map(|((n, _), _)| n.as_str()).collect();
    let mut out = format!("affected --reverse ({tier:?}): {} failed tests, {} branches", atts.len(), branches.len());
    if !fulls.is_empty() {
        out.push_str(&format!("; escalating to FULL (select everything, low confidence): {}", fulls.join(", ")));
    }
    out.push('\n');
    for a in atts {
        if a.hits.is_empty() {
            out.push_str(&format!("  {}: no branch selects it\n", a.test));
            continue;
        }
        let hs: Vec<String> = a
            .hits
            .iter()
            .map(|h| if h.full { format!("{} (low: FULL)", h.branch) } else { format!("{} (high: {})", h.branch, h.reasons.iter().filter(|r| !r.2).map(|r| r.0.as_str()).collect::<Vec<_>>().join(", ")) })
            .collect();
        out.push_str(&format!("  {}: {}\n", a.test, hs.join("; ")));
    }
    out
}

/// The failed test ids in a gate log or summary (`--failed-from`): the text after `FAILED: ` at the start of a line,
/// and whole `conformance FAILED: ...` lines; every other line (`STEP FAILED:`, counts, panics) is skipped.
fn failed_ids_of(log: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for l in log.lines().map(str::trim_end) {
        let id = if let Some(t) = l.strip_prefix("FAILED: ") {
            t.trim().to_string()
        } else if let Some(c) = l.strip_prefix("conformance FAILED: ") {
            format!("conformance:{}", c.split(':').next().unwrap_or_default().trim())
        } else {
            continue;
        };
        if !id.is_empty() && !out.contains(&id) {
            out.push(id);
        }
    }
    out
}

/// A branch's changed-file list (`--branch <name>=<path>`): one repository path per line; blank lines and `#` lines
/// are skipped.
fn branch_files(text: &str) -> Vec<String> {
    text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).map(String::from).collect()
}

fn counts(sel: &Selection) -> String {
    if sel.full.is_empty() { format!("{}t/{}c/{}l", sel.tests.len(), sel.conf.len(), sel.libs.len()) } else { "FULL".to_string() }
}

/// GATE-TIER replay proof: `records` holds `LOG <name>` / `FILES <path>...` / `FAILS <line>|<line>|...` (the output of
/// `work/GATE-TIER/failures.sh` over the gate logs). For each record with changed files, the tier's selection is
/// computed on THIS tree and every `FAILED: <test>` line is checked to be inside it. Returns the report and the
/// number of misses. A record without files is an `--only` run (not a gate) and is skipped.
pub fn replay(repo: &Repo, records: &str, tier: Tier) -> (String, usize) {
    let (mut out, mut misses) = (String::new(), 0);
    let (mut log, mut files): (String, Vec<String>) = (String::new(), Vec::new());
    let (mut gates, mut fails_seen, mut tests_tier, mut tests_wide, mut full_tier, mut flaky) = (0, 0, 0, 0, 0, 0);
    let (mut conf_tier, mut conf_wide) = (0, 0);
    // `FLAKE <test>` lines: known flakes (tracked as their own tasks), counted apart, never a miss.
    let flakes: Vec<&str> = records.lines().filter_map(|l| l.strip_prefix("FLAKE ")).map(str::trim).filter(|f| !f.is_empty()).collect();
    for line in records.lines() {
        if let Some(l) = line.strip_prefix("LOG ") {
            log = l.trim().to_string();
        } else if let Some(f) = line.strip_prefix("FILES") {
            files = f.split_whitespace().map(String::from).collect();
        } else if let Some(fails) = line.strip_prefix("FAILS") {
            if files.is_empty() {
                out.push_str(&format!("{log}: no changed files (an --only run, not a gate): skipped\n"));
                continue;
            }
            gates += 1;
            // GATE-DEV-NO-FULL: an escalation still covers everything here (the train's FULL gate runs it).
            let sel = select_with(repo, &files, false, tier, false);
            let wide = select_tier(repo, &files, Tier::Wide);
            if sel.full.is_empty() {
                tests_tier += sel.tests.len();
                tests_wide += wide.tests.len();
                conf_tier += sel.conf.len();
                conf_wide += wide.conf.len();
            } else {
                full_tier += 1;
            }
            let mut notes = Vec::new();
            for f in fails.split('|').map(str::trim).filter(|f| !f.is_empty()) {
                if let Some(t) = f.strip_prefix("FAILED: ") {
                    fails_seen += 1;
                    if !covers(&sel, t) && flakes.iter().any(|fl| t.contains(fl)) {
                        flaky += 1;
                        notes.push(format!("outside, known flake {t}"));
                    } else if !covers(&sel, t) {
                        misses += 1;
                        notes.push(format!("MISS {t}"));
                    }
                } else if f.contains("conformance (") {
                    notes.push(format!("conformance program not named in the log ({f})"));
                }
            }
            out.push_str(&format!("{log}: files={} {tier:?}={} wide={}{}{}\n", files.len(), counts(&sel), counts(&wide), if notes.is_empty() { "" } else { " | " }, notes.join("; ")));
            files.clear();
        }
    }
    out.push_str(&format!("replay {tier:?}: {gates} gates, {fails_seen} FAILED lines, {misses} misses, {flaky} outside but known flakes; test targets selected over the narrowed gates {tests_tier} ({tier:?}) vs {tests_wide} (wide), conformance programs {conf_tier} vs {conf_wide}; {full_tier} FULL\n"));
    (out, misses)
}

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
/// by `cargo xtask static` only), an xtask tool module ([`XTASK_TOOLS`]) or audit module ([`XTASK_AUDITS`]), which
/// their unit tests keep off the product path, or xtask's integration tests. `None`: it may reach one (every other
/// path, `affected.rs` itself included: the layout step of the product build calls it).
pub(crate) fn reaches_no_product(path: &str) -> Option<&'static str> {
    match classify(path)? {
        Class::Records => Some("a record or view input under records/, read by `cargo xtask static` only"),
        Class::XtaskTool => Some("an xtask tool module off the product path (XTASK_TOOLS)"),
        Class::XtaskAudit(_) => Some("an xtask audit module, a leaf no product step calls (XTASK_AUDITS)"),
        Class::XtaskTestCode => Some("xtask's integration tests (xtask/tests/)"),
        _ => None,
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_base_honours_the_env_and_falls_back_to_main() {
        assert_eq!(default_base(None), "origin/main");
        assert_eq!(default_base(Some(String::new())), "origin/main");
        assert_eq!(default_base(Some("  ".into())), "origin/main");
        assert_eq!(default_base(Some("origin/opt/lv3".into())), "origin/opt/lv3");
    }

    fn opts(args: &[&str]) -> Result<Opts, String> {
        parse_args(&args.iter().map(|a| a.to_string()).collect::<Vec<_>>(), "origin/main".into())
    }

    // XTASK-AFFECTED-EXPLICIT: no default mode. Without --list or --run there is no mode (main exits 2 with USAGE; the
    // binary's exit status is checked in xtask/tests/affected_mode.rs); --replay needs neither; both together are refused.
    #[test]
    fn affected_requires_list_or_run() {
        // Trace: no spec clause (test-harness tooling; XTASK-AFFECTED-EXPLICIT).
        assert_eq!(opts(&[]).unwrap().mode(), None);
        assert_eq!(opts(&["--base", "origin/next", "--tier", "direct", "--files", "docs/plants.md"]).unwrap().mode(), None);
        assert_eq!(opts(&["--list"]).unwrap().mode(), Some(Mode::List));
        assert_eq!(opts(&["--files", "a.rs", "--run", "--base", "x"]).unwrap().mode(), Some(Mode::Run));
        assert_eq!(opts(&["--replay", "records.txt"]).unwrap().mode(), Some(Mode::List));
        let both = opts(&["--list", "--run"]).unwrap_err();
        assert!(both.contains("--list and --run together"), "{both}");
        assert!(USAGE.contains("--list") && USAGE.contains("--run") && !USAGE.contains('\n'), "{USAGE}");
    }

    // XTASK-AFFECTED-EXPLICIT: --run hands the selection to the runner, --list does not.
    #[test]
    fn affected_run_runs_the_selection_and_list_does_not() {
        // Trace: no spec clause (test-harness tooling; XTASK-AFFECTED-EXPLICIT).
        for (flag, want_runs) in [("--run", 1), ("--list", 0)] {
            let o = opts(&["--files", "docs/plants.md", flag]).unwrap();
            let mut runs = 0;
            let mut seen_docs_note = false;
            let mut rec = |_: &Path, _: &Repo, sel: &Selection, exports: bool, _: usize| -> Result<(), String> {
                runs += 1;
                seen_docs_note = sel.notes.iter().any(|n| n.starts_with("docs/plants.md: docs only")) && sel.no_escalation() && !exports;
                Ok(())
            };
            execute(&root(), &o, o.mode().unwrap(), &mut rec).unwrap();
            assert_eq!(runs, want_runs, "{flag}");
            assert_eq!(seen_docs_note, want_runs == 1, "{flag}: the runner got the docs-only selection");
        }
        let mut fail = |_: &Path, _: &Repo, _: &Selection, _: bool, _: usize| -> Result<(), String> { Err("a selected test failed".into()) };
        let o = opts(&["--files", "docs/plants.md", "--run"]).unwrap();
        assert_eq!(execute(&root(), &o, Mode::Run, &mut fail).unwrap_err(), "a selected test failed");
    }

    // REPEAT-BUILD-ONCE: `--run --repeat 3` hands the selection to the runner three times, numbered 1, 2, 3 (run 1
    // builds, the later runs reuse it: `run_selection` keys its build on the number); a failed run fails the command
    // and is named by its number; without --repeat the runner runs once, as run 1.
    #[test]
    fn repeat_runs_the_selection_n_times_and_names_a_failed_run() {
        // Trace: no spec clause (test-harness tooling; REPEAT-BUILD-ONCE).
        for (args, want) in [(&["--files", "docs/plants.md", "--run", "--repeat", "3"][..], vec![1, 2, 3]), (&["--files", "docs/plants.md", "--run"][..], vec![1])] {
            let o = opts(args).unwrap();
            let mut runs = Vec::new();
            let mut rec = |_: &Path, _: &Repo, _: &Selection, _: bool, run: usize| -> Result<(), String> {
                runs.push(run);
                Ok(())
            };
            execute(&root(), &o, Mode::Run, &mut rec).unwrap();
            assert_eq!(runs, want, "{args:?}");
        }
        let o = opts(&["--only", "xtask", "--run", "--repeat", "3"]).unwrap();
        let mut runs = Vec::new();
        let mut second_fails = |_: &Path, _: &Repo, _: &Selection, _: bool, run: usize| -> Result<(), String> {
            runs.push(run);
            if run == 2 { Err("a selected test failed".into()) } else { Ok(()) }
        };
        let e = execute(&root(), &o, Mode::Run, &mut second_fails).unwrap_err();
        assert_eq!(runs, [1, 2, 3], "a failed run does not stop the later ones");
        assert_eq!(e, "repeat: 1 of 3 runs failed (runs 2)");
        // Only run 1 writes the log every reader of `target/affected.log` reads.
        assert_eq!((run_log_name(1).as_str(), run_log_name(2).as_str()), ("affected.log", "affected.run2.log"));
        // What `run_selection` does in each run: run 1 builds the products a selection needs and runs the checks; the
        // later runs build nothing and check nothing (the premise: every run rebuilt the traced products).
        assert!(builds_in_run(1, true) && !builds_in_run(1, false) && checks_in_run(1));
        for run in [2, 3, MAX_REPEAT] {
            assert!(!builds_in_run(run, true) && !checks_in_run(run), "run {run} rebuilds or rechecks");
        }
        // A FULL selection is refused before anything runs: its `cargo xtask test` would build the products every run.
        let o = opts(&["--files", "docs/plants.md", "--tier", "full", "--run", "--repeat", "2"]).unwrap();
        let mut never = |_: &Path, _: &Repo, _: &Selection, _: bool, _: usize| -> Result<(), String> { panic!("a FULL selection was run under --repeat") };
        let e = execute(&root(), &o, Mode::Run, &mut never).unwrap_err();
        assert!(e.starts_with("--repeat: the selection escalated to FULL"), "{e}");
        // The flag's shape: a count from 1 to MAX_REPEAT, with --run only.
        for bad in [&["--run", "--repeat", "0"][..], &["--run", "--repeat", "x"], &["--run", "--repeat"], &["--list", "--repeat", "2"], &["--repeat", "2"], &["--replay", "r.txt", "--repeat", "2"]] {
            assert!(opts(bad).is_err(), "{bad:?} was accepted");
        }
        assert_eq!(opts(&["--repeat", "5", "--run"]).unwrap().repeat, Some(5));
    }

    // TOOLS-7 (1): a failed step's FULL output lands in target/<name> (only that step's, not earlier steps'), and a
    // stale file from an earlier run is replaced; a passing step leaves its (short) output there too.
    #[test]
    fn skipped_lines_are_counted_with_their_repeats() {
        // Trace: no spec clause (test-harness reporting; TEST-SILENT-SKIPS).
        let log = "SKIPPED a: no cc\n  SKIPPED b: no msgfmt (x2)\nSKIPPED lines: 9 (x)\nskipped: old\n";
        assert_eq!(count_skips(log), 3);
    }

    #[test]
    fn near_edge_lines_from_every_step_reach_the_summary_once() {
        // Trace: no spec clause (test-harness reporting; HOT-TEXT-COUNTS-ON-PASS). The fixture holds a bound forced
        // near its edge in the nextest summary (twice, from two steps) and a layout bin 56 bytes under its budget.
        let count = "WARN near the edge (under 1% headroom): COUNT h: t [x]: 13100 of 13182 (headroom 82, 0.62%)";
        let bin = "WARN near the edge (under 1% of a 65536-byte window left): window bin 0: 64456 bytes of 64512 (headroom 56)";
        let log = format!("noise\n  {count}\nlayout: WINDOW-BIN-BYTES:   {bin}\n  {count}\nCOUNT h: t [far]: 5 of 100 (headroom 95, 95.00%)\n");
        assert_eq!(near_edge_report(&log), format!("WARN lines: 2 (bounds near the edge: under 1% headroom; not a failure)\n  {count}\n  {bin}\n"));
        assert_eq!(near_edge_report("COUNT h: t [far]: 5 of 100 (headroom 95, 95.00%)\n"), "", "nothing near the edge, no WARN heading");
    }

    #[test]
    fn step_saving_keeps_the_whole_output_of_the_failed_step() {
        let root = std::env::temp_dir().join(format!("xtask-stepsave-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("target")).unwrap();
        let log = root.join("target").join("affected.log");
        fs::write(root.join("target").join("clippy.log"), "STALE").unwrap();
        assert!(step(&root, &log, "earlier step", Command::new("sh").args(["-c", "echo earlier-output"])));
        let mut cmd = Command::new("sh");
        cmd.args(["-c", "echo 'error: first'; echo '  --> a.rs:1:1'; echo 'error: second'; echo '  --> b.rs:2:2' >&2; exit 1"]);
        assert!(!step_saving(&root, &log, "clippy --workspace", &mut cmd, "clippy.log"));
        let saved = fs::read_to_string(root.join("target").join("clippy.log")).unwrap();
        for want in ["== clippy --workspace", "error: first", "error: second", "b.rs:2:2"] {
            assert!(saved.contains(want), "missing {want:?} in {saved:?}");
        }
        assert!(!saved.contains("STALE") && !saved.contains("earlier-output"), "{saved:?}");
        let _ = fs::remove_dir_all(&root);
    }

    /// GATE-BOUNDED-PARALLEL: a step that marks `own` and waits for `other`, within an iteration budget (a hang guard,
    /// not a time bound); it fails unless the other step ran at the same time, then exits `rc`.
    fn rendezvous(own: &str, other: &str, rc: u8) -> Command {
        let mut c = Command::new("sh");
        c.args(["-c", &format!("echo out-{own}; touch {own}; i=0; while [ ! -f {other} ] && [ $i -lt 3000 ]; do sleep 0.01; i=$((i+1)); done; [ -f {other} ] || exit 9; exit {rc}")]);
        c
    }

    // The products build and the xtask tests run side by side (each waits for the other), the verdict is that of the
    // two steps run one after the other, and each step's output stays in one piece in the run's log, each step's own
    // log kept.
    #[test]
    fn the_products_and_the_xtask_tests_run_side_by_side_with_their_own_verdicts_and_logs() {
        // Trace: no spec clause (gate tooling; GATE-BOUNDED-PARALLEL, AFFECTED-LAYOUT-ROWS-2).
        for (prc, trc) in [(0u8, 0u8), (1, 0), (0, 1)] {
            let root = std::env::temp_dir().join(format!("xtask-beside-{}-{prc}{trc}", std::process::id()));
            let _ = fs::remove_dir_all(&root);
            fs::create_dir_all(root.join("target")).unwrap();
            let log = root.join("target").join("affected.log");
            let steps = vec![RunStep::new("products (cargo xtask so)", rendezvous("p", "t", prc), None, false), RunStep::new(XTASK_BESIDE_LABEL, rendezvous("t", "p", trc), Some("xtask"), false)];
            let got: Vec<Outcome> = run_steps(&root, &log, steps, 2, 4).into_iter().map(|(_, o, _)| o).collect();
            let want = |rc: u8| if rc == 0 { Outcome::Ok } else { Outcome::Failed };
            assert_eq!(got, [want(prc), want(trc)], "products rc {prc}, tests rc {trc}");
            let text = fs::read_to_string(&log).unwrap();
            let side = fs::read_to_string(root.join("target").join(STEP_LOGS).join("001.log")).unwrap();
            assert!(side.starts_with(&format!("== {XTASK_BESIDE_LABEL}\nout-t\n")) && !side.contains("out-p"), "{side:?}");
            assert!(text.starts_with("== products (cargo xtask so)\nout-p\n") && text.contains(&side) && text.ends_with(&side), "{text:?}");
            assert_eq!(text.contains("STEP FAILED: products"), prc != 0, "{text:?}");
            assert_eq!(side.contains(&format!("STEP FAILED: {XTASK_BESIDE_LABEL}")), trc != 0, "{side:?}");
            let _ = fs::remove_dir_all(&root);
        }
    }

    fn sh_step(label: &str, script: &str) -> RunStep<'static> {
        let mut c = Command::new("sh");
        c.args(["-c", script]);
        RunStep::new(label, c, None, false)
    }

    /// `sh` text that waits (an iteration budget: a hang guard, not a time bound) until `file` exists, else exits `rc`.
    fn wait_for(file: &str, rc: u8) -> String {
        format!("i=0; while [ ! -f {file} ] && [ $i -lt 3000 ]; do sleep 0.01; i=$((i+1)); done; [ -f {file} ] || exit {rc}")
    }

    // AFFECTED-LAYOUT-ROWS-2: a step starts only after the steps it needs have ended, a step that needs none runs
    // beside them, and the run's log and console read in the steps' order whatever order they end in; a step that
    // needs a later one fails instead of hanging the run.
    #[test]
    fn steps_start_after_the_steps_they_need_and_read_in_their_order() {
        // Trace: no spec clause (gate tooling; AFFECTED-LAYOUT-ROWS-2).
        let root = std::env::temp_dir().join(format!("xtask-steps-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("target")).unwrap();
        let log = root.join("target").join("affected.log");
        let a = sh_step("a", &format!("echo out-a; touch a; {}; touch a.done", wait_for("c", 9)));
        let mut b = sh_step("b", "[ -f a.done ] || exit 7; echo out-b");
        b.after.push(0);
        let c = sh_step("c", &format!("touch c; {}; echo out-c", wait_for("a", 9)));
        let got = run_steps(&root, &log, vec![a, b, c], 3, 4);
        assert!(got.iter().all(|(_, o, _)| *o == Outcome::Ok), "{got:?}");
        let text = fs::read_to_string(&log).unwrap();
        let at = |s: &str| text.find(s).unwrap_or_else(|| panic!("{s:?} not in {text:?}"));
        assert!(at("== a\nout-a\n") < at("== b\nout-b\n") && at("== b\nout-b\n") < at("== c\nout-c\n"), "{text:?}");
        // A step that needs a later step: it fails, named in the log, and the others still run.
        let mut first = sh_step("first", "echo out-first");
        first.after.push(1);
        let got = run_steps(&root, &log, vec![first, sh_step("second", "echo out-second")], 2, 4);
        assert_eq!(got.iter().map(|(_, o, _)| *o).collect::<Vec<_>>(), [Outcome::Failed, Outcome::Ok]);
        let text = fs::read_to_string(&log).unwrap();
        assert!(text.contains("STEP FAILED: first: it waits for a step that does not come before it") && !text.contains("out-first") && text.contains("out-second"), "{text:?}");
        let _ = fs::remove_dir_all(&root);
    }

    // AFFECTED-LAYOUT-ROWS-2: two steps that run test-group binaries never run at once (a nextest group orders its
    // tests within one run only), while a step outside the groups runs beside them.
    #[test]
    fn two_test_group_steps_never_run_at_once() {
        // Trace: no spec clause (gate tooling; AFFECTED-LAYOUT-ROWS-2).
        let root = std::env::temp_dir().join(format!("xtask-groups-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("target")).unwrap();
        let log = root.join("target").join("affected.log");
        let mut g1 = sh_step("g1", &format!("touch g1.started; {}; touch g1.ended", wait_for("n", 9)));
        g1.group = true;
        // Were it started beside g1, it would see g1 started and not ended.
        let mut g2 = sh_step("g2", &format!("{}; [ -f g1.ended ] || exit 8", wait_for("g1.started", 9)));
        g2.group = true;
        let n = sh_step("n", &format!("touch n; {}", wait_for("g1.started", 9)));
        let got = run_steps(&root, &log, vec![g1, g2, n], 3, 4);
        assert!(got.iter().all(|(_, o, _)| *o == Outcome::Ok), "{got:?} {}", fs::read_to_string(&log).unwrap_or_default());
        let _ = fs::remove_dir_all(&root);
    }

    // AFFECTED-LAYOUT-ROWS-2: the binaries of the nextest test groups are read from the grouped overrides; any other
    // form of a grouped filter (a test name, a pattern) gives none, so no test step runs beside another; a unit-test
    // binary is the crate's name with `_`. PRODUCTS-AREA-BINARIES leg 3: a whole area binary is grouped as
    // `binary_id(<package>::<area>)`, and each of its modules is then in the group.
    #[test]
    fn the_test_group_binaries_come_from_the_grouped_overrides_or_none() {
        // Trace: no spec clause (gate tooling; AFFECTED-LAYOUT-ROWS-2).
        let live = test_group_binaries(&read(&root().join(".config/nextest.toml"))).expect("the live grouped filters are binary names");
        let pkg = crate::products_area::PACKAGE;
        assert!(live.contains(&format!("{pkg}::system")) && !live.contains("aio_products"), "{live:?}");
        let grouped = |c: &str, t: &str| in_test_group(Some(&live), c, false, &[t]);
        assert!(grouped(pkg, "dns_products") && grouped(pkg, "admin_products") && !grouped("niji", "aio_products") && !grouped(pkg, "getopt_products"), "{live:?}");
        let cfg = |filter: &str| format!("[test-groups]\nonly = {{ max-threads = 1 }}\n[[profile.default.overrides]]\n# a filter here\nfilter = {filter}\ntest-group = \"only\"\n[[profile.default.overrides]]\nfilter = \"test(/^x/)\"\npriority = 1\n");
        assert_eq!(test_group_binaries(&cfg("\"binary(=a_b) | binary(=c-d)\"")), Some(["a_b", "c-d"].map(String::from).into()));
        assert_eq!(test_group_binaries(&cfg("\"\"\"\nbinary(=a)\n| binary(=b)\n\"\"\"")), Some(["a", "b"].map(String::from).into()));
        assert_eq!(test_group_binaries(&cfg("\"binary_id(p-q::a) | binary(=b)\"")), Some(["p-q::a", "b"].map(String::from).into()));
        assert_eq!(test_group_binaries(&cfg("\"binary(=a) | test(=t)\"")), None);
        assert_eq!(test_group_binaries(&cfg("\"binary(~a)\"")), None);
        assert_eq!(test_group_binaries(&cfg("\"binary_id(a)\"")), None, "a binary id names its package");
        assert_eq!(test_group_binaries(&cfg("\"binary(=p::a)\"")), None, "a binary name has no package");
        assert_eq!(test_group_binaries(&cfg("\"binary_id(p::a) & test(/^m::/)\"")), None);
        let g: BTreeSet<String> = ["niji_boundary", "dns_products"].map(String::from).into();
        assert!(in_test_group(Some(&g), "niji-boundary", true, &[]) && !in_test_group(Some(&g), "niji-boundary", false, &["x"]));
        assert!(in_test_group(Some(&g), "niji", false, &["x", "dns_products"]) && !in_test_group(Some(&g), "niji", true, &["x"]));
        assert!(in_test_group(None, "niji", false, &["x"]));
    }

    // AFFECTED-LAYOUT-ROWS-2: a crate's first pass splits into what runs no products (beside the products build) and
    // what may (after it): a products target, a target the repository does not know, unit tests whose sources name
    // the products or of a crate it does not know.
    #[test]
    fn the_first_pass_splits_at_what_runs_the_products() {
        // Trace: no spec clause (gate tooling; AFFECTED-LAYOUT-ROWS-2).
        let r = root();
        let mut repo = Repo::load(&r);
        for (name, products) in [("pure_fixture", false), ("products_fixture", true)] {
            repo.targets.push(Target { krate: "niji-math".into(), name: name.into(), sections: BTreeSet::new(), refs: BTreeSet::new(), support: BTreeSet::new(), products, text: String::new(), own: 0, uses: None });
        }
        let (early, early_lib, late, late_lib) = first_pass_split(&repo, &r, "niji-math", &["pure_fixture", "products_fixture", "elem_products", "no_such_target"], true);
        assert_eq!((early, early_lib, late, late_lib), (vec!["pure_fixture"], true, vec!["products_fixture", "elem_products", "no_such_target"], false));
        assert_eq!(first_pass_split(&repo, &r, "niji-math", &[], false), (vec![], false, vec![], false));
        assert_eq!(first_pass_split(&repo, &r, "no-such-crate", &[], true), (vec![], false, vec![], true));
    }

    // AFFECTED-LAYOUT-ROWS-2: beside other steps a test step gets its share of the CPUs' test threads; alone, nothing
    // is set; a count the caller set is kept.
    #[test]
    fn a_test_step_beside_others_gets_its_share_of_the_test_threads() {
        // Trace: no spec clause (gate tooling; AFFECTED-LAYOUT-ROWS-2).
        let env = |c: &Command, k: &str| c.get_envs().find(|(n, _)| *n == k).and_then(|(_, v)| v).map(|v| v.to_string_lossy().into_owned());
        let mut alone = Command::new("true");
        share_test_threads(&mut alone, 48, 1);
        assert_eq!(alone.get_envs().count(), 0);
        let mut beside = Command::new("true");
        share_test_threads(&mut beside, 48, 4);
        for (var, n) in [("NEXTEST_TEST_THREADS", crate::nextest::test_threads(12)), ("RUST_TEST_THREADS", 12)] {
            let want = if std::env::var_os(var).is_some() { None } else { Some(n.to_string()) };
            assert_eq!(env(&beside, var), want, "{var}");
        }
        let mut tiny = Command::new("true");
        share_test_threads(&mut tiny, 2, 4);
        if std::env::var_os("RUST_TEST_THREADS").is_none() {
            assert_eq!(env(&tiny, "RUST_TEST_THREADS").as_deref(), Some("1"));
        }
    }

    // The xtask tests that run products (`transcripts` runs `target/niji/ldconfig`) come after the products build;
    // the unit tests and every other xtask target go beside it; every target is in exactly one of the two commands
    // (cargo's rule: `tests/*.rs` and `tests/*/main.rs`, nothing else), so none is dropped.
    #[test]
    fn the_xtask_targets_that_run_products_wait_for_the_products() {
        // Trace: no spec clause (gate tooling; GATE-BOUNDED-PARALLEL).
        let named = |v: &[String]| v.windows(2).filter(|w| w[0] == "--test").map(|w| w[1].clone()).collect::<Vec<_>>();
        let fx = std::env::temp_dir().join(format!("xtask-split-{}", std::process::id()));
        let _ = fs::remove_dir_all(&fx);
        let t = fx.join("xtask").join("tests");
        for d in ["dir_plain", "dir_products", "fixtures/sub"] {
            fs::create_dir_all(t.join(d)).unwrap();
        }
        for (f, text) in [("plain.rs", "fn main() {}"), ("runs.rs", "let p = root.join(\"target/niji/ldconfig\");"), ("notes.txt", "target/niji"), ("dir_plain/main.rs", "mod helper;"), ("dir_plain/helper.rs", ""), ("dir_products/main.rs", "mod helper;"), ("dir_products/helper.rs", "target/niji-test/iconv"), ("fixtures/sub/x.rs", "")] {
            fs::write(t.join(f), text).unwrap();
        }
        let (beside, after, units) = xtask_test_split(&fx);
        assert_eq!(beside, ["test", "-p", "xtask", "--bins", "--test", "dir_plain", "--test", "plain"], "no unit test reads products: no filter");
        assert!(units.is_empty(), "{units:?}");
        assert_eq!(after[..3], ["test", "-p", "xtask"], "{after:?}");
        assert_eq!((named(&beside), named(&after)), (vec!["dir_plain".to_string(), "plain".into()], vec!["dir_products".to_string(), "runs".into()]));
        // AFFECTED-LAYOUT-ROWS-2: unit tests that read products (`reads_live`, and `later` through the helper after
        // the file's last test) are skipped beside the build and run after it by the same names; `plain` names one of
        // them, so it runs unfiltered after the build too. A test that only writes text naming a product stays.
        let s = fx.join("xtask").join("src");
        fs::create_dir_all(s.join("sub")).unwrap();
        let unit = "#[test]\nfn reads_live() {\n    let real = root.join(\"target/niji\");\n}\n#[test]\nfn unrelated() {\n    let x = \"target/niji\";\n}\n";
        fs::write(s.join("a.rs"), unit).unwrap();
        fs::write(s.join("sub").join("b.rs"), "#[test]\nfn later() {\n    helper();\n}\nfn helper() {\n    let n = dir.join(\"niji\");\n}\n").unwrap();
        fs::write(t.join("plain.rs"), "fn main() { /* reads_live */ }").unwrap();
        let (beside, after, units) = xtask_test_split(&fx);
        let _ = fs::remove_dir_all(&fx);
        assert_eq!(beside, ["test", "-p", "xtask", "--bins", "--test", "dir_plain", "--", "--skip", "later", "--skip", "reads_live"], "{beside:?}");
        assert_eq!(units, ["test", "-p", "xtask", "--bins", "--", "later", "reads_live"], "{units:?}");
        assert_eq!(named(&after), ["dir_products", "plain", "runs"], "{after:?}");
        // The live tree: `transcripts` (it runs `target/niji/ldconfig`) waits, the other targets go beside; the
        // manifest lint unit test (it reads `target/niji`) runs after the build.
        let (beside, after, units) = xtask_test_split(&root());
        let (b, a) = (named(&beside), named(&after));
        assert!(a.contains(&"transcripts".to_string()) && !b.contains(&"transcripts".to_string()), "{beside:?} {after:?}");
        assert!(["affected_mode", "header_p2_fixed_rows", "probe_client"].iter().all(|n| b.contains(&n.to_string())), "{beside:?} {after:?}");
        let lint = "a_product_build_leaves_no_earlier_product_for_the_manifest_lint".to_string();
        assert!(units.contains(&lint) && beside.windows(2).any(|w| w[0] == "--skip" && w[1] == lint), "{beside:?} {units:?}");
        println!("unit tests run after the products: {:?}", &units[5..]);
    }

    #[test]
    fn xtask_steps_after_the_products_build_say_the_products_are_built() {
        // no spec clause (test-harness tooling; TRANSCRIPTS-SKIP-NO-ICONV, D-X.197): an xtask step that waits for the
        // products build carries the variable that makes a missing product fail the xtask tests; a step that may
        // run beside the build has it removed, also when the gate's own environment holds it.
        let built = crate::nextest::PRODUCTS_BUILT;
        let var = |s: &RunStep<'_>| s.cmd.get_envs().find(|(k, _)| *k == built.0).map(|(_, v)| v.map(|v| v.to_string_lossy().into_owned()));
        let args = ["test".to_string(), "-p".to_string(), "xtask".to_string()];
        let after = xtask_test_step("cargo", "after", &args, Some(3));
        assert_eq!(var(&after), Some(Some(built.1.to_string())), "the step after the products build");
        assert_eq!((after.after.as_slice(), after.tests, after.krate.as_deref()), (&[3][..], true, Some("xtask")));
        let beside = xtask_test_step("cargo", "beside", &args, None);
        assert_eq!(var(&beside), Some(None), "a step beside the products build: removed");
        assert!(beside.after.is_empty());
    }

    // The memory room is the smallest `memory.max` on the cgroup's path (`max` is no limit); side by side needs
    // `SIDE_BY_SIDE_BYTES`, and an unreadable limit runs the steps one after the other.
    #[test]
    fn side_by_side_needs_the_measured_memory_under_the_smallest_cgroup_limit() {
        // Trace: no spec clause (gate tooling; GATE-BOUNDED-PARALLEL).
        let fs_of = |m: &'static [(&'static str, &'static str)]| move |p: &str| m.iter().find(|(k, _)| *k == p).map(|(_, v)| (*v).to_string());
        let nested = fs_of(&[("/sys/fs/cgroup/a/memory.max", "17179869184\n"), ("/sys/fs/cgroup/a/b/memory.max", "8589934592\n"), ("/sys/fs/cgroup/a/b/c/memory.max", "max\n")]);
        assert_eq!(cgroup_limit("1:name=x:/q\n0::/a/b/c\n", &nested), Some(8 << 30));
        assert_eq!(cgroup_limit("0::/a/b/\n", &nested), Some(8 << 30));
        assert_eq!(cgroup_limit("0::/\n", &nested), None);
        assert_eq!(cgroup_limit("0::a/b\n", &nested), None);
        assert_eq!(cgroup_limit("1:memory:/a\n", &nested), None);
        // AFFECTED-LAYOUT-ROWS-2: steps at a time: memory first (one below the measured pair), then one per
        // STEP_CPUS free CPUs (the run's own, at most the host's free ones; unknown: none free), never fewer than the
        // pair.
        let slots = |room: Option<u64>, cpus: usize, host: Option<usize>| step_slots(room, cpus, host).0;
        assert_eq!(slots(Some(SIDE_BY_SIDE_BYTES), 96, Some(96)), 2);
        assert_eq!(slots(Some(SIDE_BY_SIDE_BYTES - 1), 96, Some(96)), 1);
        assert_eq!(slots(None, 96, Some(96)), 1);
        assert_eq!(slots(Some(16 << 30), 48, Some(47)), 3);
        assert_eq!(slots(Some(16 << 30), 96, Some(96)), 5);
        assert_eq!(slots(Some(16 << 30), 12, Some(12)), 2);
        assert_eq!(slots(Some(16 << 30), 48, Some(0)), 2);
        assert_eq!(slots(Some(16 << 30), 48, None), 2);
        // A run held to 36 CPUs on a host with 43 free: the run's 36 count (3 steps), not 43 or 36 minus the load.
        assert_eq!(slots(Some(16 << 30), 36, Some(43)), 3);
        assert_eq!(slots(Some(16 << 30), 36, Some(30)), 2);
        // The host's free CPUs: online `cpuN` lines (not the `cpu` total) minus the load, rounded up.
        let stat = "cpu  1 2 3\ncpu0 1 2 3\ncpu1 1 2 3\ncpu2 1 2 3\ncpu3 1 2 3\nintr 5\n";
        assert_eq!(host_free_cpus(stat, "0.00 0.1 0.2 1/100 7\n"), Some(4));
        assert_eq!(host_free_cpus(stat, "1.2 0.1 0.2 1/100 7\n"), Some(2));
        assert_eq!(host_free_cpus(stat, "9.0 0.1 0.2 1/100 7\n"), Some(0));
        assert_eq!(host_free_cpus(stat, ""), None);
        assert_eq!(host_free_cpus("intr 5\n", "0.5 0 0 1/1 1\n"), None);
    }

    /// XTASK-AFFECTED-FAIL-EARLY: an env-gated fixture. It passes unless `NIJI_AFFECTED_FAIL_FIXTURE` is set; with it
    /// set, `NIJI_AFFECTED_FAIL_FIXTURE=1 cargo xtask affected --only xtask --run` shows a real failed test step's
    /// report (the end-to-end plant in handoff/XTASK-AFFECTED-FAIL-EARLY-plants.txt).
    #[test]
    fn affected_fail_early_fixture() {
        // Trace: no spec clause (test-harness reporting fixture; XTASK-AFFECTED-FAIL-EARLY).
        if std::env::var_os("NIJI_AFFECTED_FAIL_FIXTURE").is_some() {
            panic!("FIXTURE-PANIC-MARKER: this test fails on purpose because NIJI_AFFECTED_FAIL_FIXTURE is set");
        }
    }

    /// The output of `cargo test -p niji-x` with one failure in the unit tests and one in `tests/sweep.rs`.
    const CARGO_TEST_FAILS: &str = "   Compiling niji-x v0.1.0\n    Finished `test` profile [unoptimized] target(s) in 1.00s\n     Running unittests src/lib.rs (target/debug/deps/niji_x-0123abcd)\n\nrunning 2 tests\ntest a::passes ... ok\ntest a::breaks ... FAILED\n\nfailures:\n\n---- a::breaks stdout ----\n\nthread 'a::breaks' panicked at src/a.rs:9:5:\nassertion `left == right` failed\n  left: 1\n right: 2\nnote: run with `RUST_BACKTRACE=1` environment variable to display a backtrace\n\n\nfailures:\n    a::breaks\n\ntest result: FAILED. 1 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s\n\n     Running tests/sweep.rs (target/debug/deps/sweep-89abcdef)\n\nrunning 1 test\ntest edge ... FAILED\n\nfailures:\n\n---- edge stdout ----\nthread 'edge' panicked at tests/sweep.rs:3:5:\nL1\nL2\nL3\nL4\nL5\n\nfailures:\n    edge\n\ntest result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s\n";

    // A failed test step names its failing tests and their panics right under its FAIL line, before the next step's
    // line; a passing test step prints its line only; an earlier step's output is not read.
    #[test]
    fn a_failed_test_step_names_its_failures_under_its_fail_line() {
        // Trace: no spec clause (test-harness reporting; XTASK-AFFECTED-FAIL-EARLY).
        let root = std::env::temp_dir().join(format!("xtask-failearly-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("target")).unwrap();
        let log = root.join("target").join("affected.log");
        fs::write(root.join("fails.txt"), CARGO_TEST_FAILS).unwrap();
        let mut out: Vec<u8> = Vec::new();
        let sh = |script: &str| {
            let mut c = Command::new("sh");
            c.args(["-c", script]);
            c
        };
        assert_eq!(step_out(&root, &log, "test -p niji-w", &mut sh("echo '---- old stdout ----'; echo \"thread 'old' panicked at x\"; exit 0"), Some("niji-w"), &mut out), Outcome::Ok);
        let passing = String::from_utf8(out.clone()).unwrap();
        assert_eq!(passing.lines().count(), 1, "a passing step printed more than its line: {passing:?}");
        assert_eq!(step_out(&root, &log, "test -p niji-x", &mut sh("cat fails.txt; exit 101"), Some("niji-x"), &mut out), Outcome::Failed);
        assert_eq!(step_out(&root, &log, "test -p niji-z", &mut sh("exit 0"), Some("niji-z"), &mut out), Outcome::Ok);
        let got = String::from_utf8(out).unwrap();
        let lines: Vec<&str> = got.lines().map(|l| l.split_once("s  ").map_or(l, |(_, r)| r)).collect();
        let want = [
            "ok    test -p niji-w".to_string(),
            "FAIL  test -p niji-x".to_string(),
            "        failing tests (2):".to_string(),
            "          niji-x a::breaks".to_string(),
            "            | thread 'a::breaks' panicked at src/a.rs:9:5:".to_string(),
            "            | assertion `left == right` failed".to_string(),
            "            |   left: 1".to_string(),
            "            |  right: 2".to_string(),
            "          niji-x::sweep edge".to_string(),
            "            | thread 'edge' panicked at tests/sweep.rs:3:5:".to_string(),
            "            | L1".to_string(),
            "            | L2".to_string(),
            "            | L3".to_string(),
            "            | L4".to_string(),
            format!("        full output: {} (this step from line 4)", log.display()),
            "ok    test -p niji-z".to_string(),
        ];
        assert_eq!(lines, want, "the console was {got:?}");
        let _ = fs::remove_dir_all(&root);
    }

    // nextest's format: status and output header lines name the binary id and test, `xtask nextest` adds a `---- `
    // line per failure. At most 10 tests are shown (with the count of the rest), long lines are cut, a failure
    // without a panic says so, a panic under another test's line is not attributed, and a step naming no failing
    // test shows its first error lines.
    #[test]
    fn the_failed_test_report_reads_nextest_output_and_stays_bounded() {
        // Trace: no spec clause (test-harness reporting; XTASK-AFFECTED-FAIL-EARLY).
        let mut own = String::from("== test -p niji-y\n    Starting 14 tests across 1 binary\n        SIGSEGV [   0.010s] (  1/14) niji-y::t crash\n");
        own.push_str("        PASS [   0.001s] (  2/14) niji-y::t fine\nthread 'fine' panicked at tests/t.rs:1:1:\nnot this one\n");
        // nextest 0.9.1xx (as on the build hosts, 11-06): indented output under `stdout ───` / `stderr ───`; case_1
        // has the older `──── STDERR: <binary id> <test>` header, which names the test.
        for i in 0..12 {
            let (out_h, err_h, ind) = if i == 1 { (format!("──── STDOUT:             niji-y::t case_{i}"), format!("──── STDERR:             niji-y::t case_{i}"), "") } else { ("  stdout ───".to_string(), "  stderr ───".to_string(), "    ") };
            own.push_str(&format!("        FAIL [   0.010s] ({:>3}/14) niji-y::t case_{i}\n{out_h}\n\n{ind}running 1 test\n{ind}test case_{i} ... FAILED\n\n{ind}failures:\n\n{ind}failures:\n{ind}    case_{i}\n\n{ind}test result: FAILED. 0 passed; 1 failed\n\n", i + 3));
            own.push_str(&format!("{err_h}\n\n{ind}thread 'case_{i}' (12{i}) panicked at tests/t.rs:{i}:1:\n{ind}boom {i}{}\n{ind}note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace\n\n", if i == 0 { "x".repeat(400) } else { String::new() }));
        }
        own.push_str("     Summary [   0.200s] 14 tests run: 1 passed, 13 failed\n---- niji-y::t crash stdout ----\n");
        for i in 0..12 {
            own.push_str(&format!("---- niji-y::t case_{i} stdout ----\n"));
        }
        let r = failed_tests_report(&own, "niji-y", Path::new("/x/affected.log"), 7);
        for want in [
            "        failing tests (13):\n          niji-y::t crash\n            (no panic message in the output; see the log)\n          niji-y::t case_0\n            | thread 'case_0' (120) panicked at tests/t.rs:0:1:\n            | boom 0xxx",
            "xxx [line cut]\n          niji-y::t case_1\n            | thread 'case_1' (121) panicked at tests/t.rs:1:1:\n            | boom 1\n          niji-y::t case_2\n",
            "          niji-y::t case_8\n            | thread 'case_8' (128) panicked at tests/t.rs:8:1:\n            | boom 8\n          ... and 3 more failing tests",
            "        full output: /x/affected.log (this step from line 7)\n",
        ] {
            assert!(r.contains(want), "missing {want:?} in {r}");
        }
        assert!(!r.contains("case_9\n") && !r.contains("'fine'") && !r.contains("not this one"), "{r}");
        assert!(r.lines().all(|l| l.chars().count() <= EARLY_WIDTH + 30), "a line was not cut: {r}");
        let build = failed_tests_report("== test -p niji-y\nerror[E0425]: cannot find value `x` in this scope\n  --> tests/t.rs:1:1\n", "niji-y", Path::new("/x/affected.log"), 1);
        assert_eq!(build, "        no failing test named in the step's output (a build error, or a runner that did not finish)\n          error[E0425]: cannot find value `x` in this scope\n        full output: /x/affected.log (this step from line 1)\n");
    }

    /// A temporary root whose `conformance/run.sh` stands in for the real runner, printing its message formats:
    /// `good` passes; `bad` exits with status 134 (SIGABRT) and a missing stderr text, 5 stdout and 50 stderr lines
    /// (the last one far wider than the cut); `nobuild` does not build and has an earlier run's stdout and stderr.
    fn fake_conformance_root(tag: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("xtask-conf-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("conformance").join("build")).unwrap();
        fs::create_dir_all(root.join("target")).unwrap();
        let script = r#"b=conformance/build; fail=0; pass=0
for n in "$@"; do
  case $n in
  good) pass=$((pass + 1)) ;;
  bad) i=1; while [ $i -le 5 ]; do echo "out-$i"; i=$((i + 1)); done > $b/bad.log.stdout
       i=1; while [ $i -le 49 ]; do echo "err-$i"; i=$((i + 1)); done > $b/bad.log.stderr
       printf 'FAIL: strlen returned 3 %0500d\n' 7 >> $b/bad.log.stderr
       echo "conformance: bad: status 134, expected 0"; echo "conformance: bad: stderr lacks: wanted text"
       echo "conformance: FAIL bad (stderr: conformance/build/bad.log.stderr)"; fail=$((fail + 1)) ;;
  nobuild) echo STALE-STDOUT > $b/nobuild.log.stdout; echo STALE-STDERR > $b/nobuild.log.stderr
       echo "x.c:1: error: boom" > $b/nobuild.log
       echo "conformance: FAIL nobuild (does not build; see conformance/build/nobuild.log)"; fail=$((fail + 1)) ;;
  lhbad) echo STALE-LH-OUT > $b/lhbad.log.stdout; echo STALE-LH-ERR > $b/lhbad.log.stderr
       echo "lh-out" > $b/lhbad.lh.log.stdout; echo "lh-err" > $b/lhbad.lh.log.stderr
       echo "conformance: FAIL lhbad (stderr: conformance/build/lhbad.lh.log.stderr)"; fail=$((fail + 1)) ;;
  lhnobuild) echo "STALE-LH-BUILD" > $b/lhnobuild.log; echo "lh.c:1: error: lh boom" > $b/lhnobuild.lh.log
       echo "conformance: FAIL lhnobuild (does not build against libniji; see conformance/build/lhnobuild.lh.log)"; fail=$((fail + 1)) ;;
  dyn) echo STALE-DYN-OUT > $b/dyn.log.stdout; echo STALE-DYN-ERR > $b/dyn.log.stderr
       echo "dyn-ref-out" > $b/dyn.log.ref.stdout; echo "dyn-niji-out" > $b/dyn.log.niji.stdout
       echo "dyn-niji-err" > $b/dyn.log.niji.stderr
       echo "conformance: dyn (libniji): status 139, expected 0"; echo "conformance: dyn (libniji): stderr lacks: dyn text"
       echo "conformance: FAIL dyn on libniji (stderr: conformance/build/dyn.log.niji.stderr)"; fail=$((fail + 1)) ;;
  esac
done
echo "conformance: $pass passed, $fail failed"; [ $fail -eq 0 ]
"#;
        fs::write(root.join("conformance").join("run.sh"), script).unwrap();
        root
    }

    // Trace: no spec clause (test-harness reporting, D-X.27): a failed conformance program's name, its end (signal by
    // name, the missing stderr text) and the bounded tails of its stdout and stderr reach the report `affected` prints;
    // a program that did not build shows its build log, not an earlier run's output; a passing program adds nothing.
    #[test]
    fn a_failed_conformance_program_reports_its_end_and_output_tails() {
        let root = fake_conformance_root("fail");
        let log = root.join("target").join("affected.log");
        assert!(step(&root, &log, "earlier step", Command::new("sh").args(["-c", "echo 'conformance: FAIL earlier (stderr: x)'"])));
        let (ok, report) = run_conformance(&root, &log, &["good", "bad", "nobuild"]);
        assert!(!ok, "{report}");
        for want in [
            "conformance FAILED: bad: killed by signal 6 SIGABRT (status 134), expected 0; stderr lacks: wanted text\n",
            "  stdout (5 lines):\n    | out-1\n",
            "    | out-5\n",
            "  stderr: last 40 of 50 lines (10 cut; whole file ",
            "    | err-11\n",
            "    | FAIL: strlen returned 3 000",
            " ... (224 more characters cut)\n",
            "conformance FAILED: nobuild: does not build; see conformance/build/nobuild.log\n  build log (1 lines):\n    | x.c:1: error: boom\n",
        ] {
            assert!(report.contains(want), "missing {want:?} in:\n{report}");
        }
        for not in ["| err-10\n", "STALE-", "good", "earlier"] {
            assert!(!report.contains(not), "unexpected {not:?} in:\n{report}");
        }
        let (ok, report) = run_conformance(&root, &log, &["good"]);
        assert!(ok && report.is_empty(), "a passing program printed: {report:?}");
        let _ = fs::remove_dir_all(&root);
    }

    // Trace: no spec clause (test-harness reporting, D-X.27): under --niji-headers run.sh writes `<name>.lh.log*` and
    // names those files in its FAIL lines; the report shows them, not a default-mode run's files of the same program.
    #[test]
    fn a_failed_niji_headers_conformance_program_reports_its_own_files() {
        let root = fake_conformance_root("lh");
        let log = root.join("target").join("affected.log");
        let (ok, report) = run_conformance(&root, &log, &["good", "lhbad", "lhnobuild"]);
        assert!(!ok, "{report}");
        for want in [
            "  stdout (1 lines):\n    | lh-out\n  stderr (1 lines):\n    | lh-err\n",
            "conformance FAILED: lhnobuild: does not build against libniji; see conformance/build/lhnobuild.lh.log\n  build log (1 lines):\n    | lh.c:1: error: lh boom\n",
        ] {
            assert!(report.contains(want), "missing {want:?} in:\n{report}");
        }
        assert!(!report.contains("STALE-"), "a default-mode file was shown:\n{report}");
        let _ = fs::remove_dir_all(&root);
    }

    // Trace: no spec clause (test-harness reporting, D-X.27, CONF-DYN-HELPERS): a dynamic-link program failing on libniji
    // reports libniji's end with the run named and the tails of libniji's own stdout and stderr, not the reference's run
    // or the static-mode files of an earlier build.
    #[test]
    fn a_failed_dynamic_link_conformance_program_reports_the_failing_run() {
        let root = fake_conformance_root("dyn");
        let log = root.join("target").join("affected.log");
        let (ok, report) = run_conformance(&root, &log, &["good", "dyn"]);
        assert!(!ok, "{report}");
        let want = "conformance FAILED: dyn: libniji: killed by signal 11 SIGSEGV (status 139), expected 0; libniji: stderr lacks: dyn text\n  stdout (1 lines):\n    | dyn-niji-out\n  stderr (1 lines):\n    | dyn-niji-err\n";
        assert!(report.contains(want), "missing {want:?} in:\n{report}");
        for not in ["STALE-", "dyn-ref-out", "good"] {
            assert!(!report.contains(not), "unexpected {not:?} in:\n{report}");
        }
        let _ = fs::remove_dir_all(&root);
    }

    // Trace: no spec clause (test-harness reporting, D-X.27): a failed step naming no program still shows how it ended.
    #[test]
    fn a_conformance_step_failing_without_a_program_shows_its_end() {
        let report = conformance_failures(Path::new("/nonexistent"), "== conformance (1 programs)\nrun.sh: 3: cc: not found\n");
        assert!(report.contains("named no failed program") && report.contains("    | run.sh: 3: cc: not found\n"), "{report}");
        assert_eq!(describe_status("status 3, expected 0"), "exit status 3, expected 0");
        assert_eq!(describe_status("status 139, expected signal 6"), "killed by signal 11 SIGSEGV (status 139), expected signal 6");
        assert_eq!(describe_status("stderr lacks: x"), "stderr lacks: x");
    }

    // Trace: no spec clause (D-X.27): the report reads `run.sh`'s own lines and files; this fails when their format moves.
    #[test]
    fn the_conformance_report_matches_the_runner_formats() {
        let run = fs::read_to_string(root().join("conformance").join("run.sh")).unwrap();
        for want in [
            // The FAIL lines print `${log#"$root/"}`: `conformance/build/<name>.log` (or `<name>.lh.log` under
            // --niji-headers), the paths conformance_failures takes the file names from.
            r#"root=$(cd "$here/.." && pwd)"#,
            r#"log="$here/build/$name.log""#,
            r#"[ -z "$lh" ] || log="$here/build/$name.lh.log""#,
            r#"2>"$log.stderr" >"$log.stdout""#,
            r#"echo "conformance: $1: status $rc, expected $want_exit""#,
            r#"echo "conformance: $1: stderr lacks: $text""#,
            r#"verdict "$name" "$log.stderr""#,
            r#"echo "conformance: FAIL $name (stderr: ${log#"$root/"}.stderr)""#,
            r#"echo "conformance: FAIL $name (does not build; see ${log#"$root/"})""#,
            r#"echo "conformance: FAIL $name ($hbad; see ${log#"$root/"})""#,
            r#"run_dyn "$exe" "$hdir" ref"#,
            r#"verdict "$name (reference)" "$log.ref.stderr""#,
            r#"echo "conformance: FAIL $name on the reference (stderr: ${log#"$root/"}.ref.stderr)""#,
            r#"run_dyn "$exe-niji" "$ldir" niji"#,
            r#"verdict "$name (libniji)" "$log.niji.stderr""#,
            r#"echo "conformance: FAIL $name on libniji (stderr: ${log#"$root/"}.niji.stderr)""#,
            r#"2>"$log.$3.stderr" >"$log.$3.stdout""#,
        ] {
            assert!(run.contains(want), "conformance/run.sh no longer has {want:?}: update conformance_failures");
        }
    }

    fn root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).parent().map(Path::to_path_buf).unwrap_or_default()
    }

    fn repo() -> &'static Repo {
        static REPO: std::sync::OnceLock<Repo> = std::sync::OnceLock::new();
        // The sync's `.changed.hdr` (present in a VM tree) must not decide the unit tests: no header diff here.
        REPO.get_or_init(|| Repo { hdr_diff: None, xtask_diff: None, entry_diff: None, ..Repo::load(&root()) })
    }

    // TOOLS-7 (3): only one-line `niji_*` declarations are mappable; anything structural is not.
    #[test]
    fn header_symbols_reads_one_line_declarations_only() {
        let head = "diff --git a/csys/include/h.h b/csys/include/h.h\n--- a/csys/include/h.h\n+++ b/csys/include/h.h\n@@ -1,0 +2,3 @@\n";
        let d = |body: &str| format!("diff --git a/other.h b/other.h\n+struct s {{\n{head}{body}");
        assert_eq!(header_symbols(&d("+/* c */\n+void *niji_a(void *d, const void *s, unsigned long n);\n-int niji_b(void);\n"), "csys/include/h.h"), Some(vec!["niji_a".to_string(), "niji_b".to_string()]));
        for bad in ["+struct niji_s {\n", "+#define NIJI_X(a) (a)\n", "+int niji_a(int a,\n", "+typedef int niji_t;\n", "+int not_ours(void);\n", "+static inline int niji_i(void) { return 0; }\n", "+/* only a comment */\n"] {
            assert_eq!(header_symbols(&d(bad), "csys/include/h.h"), None, "{bad:?}");
        }
        assert_eq!(header_symbols(&d("+int niji_a(void);\n"), "csys/include/zzz.h"), None, "other file's lines are not this file's");
    }

    // no spec clause: HEADERS-ABI-REGEN. A layouts.tsv change runs the abi-gen, headers-gen and stubs checks first,
    // in every tier (it still escalates); a table that feeds one generator only selects none.
    #[test]
    fn layouts_table_selects_the_generator_prechecks() {
        for tier in [Tier::Direct, Tier::Wide, Tier::Full] {
            let s = select_tier(repo(), &["spec/abi/layouts.tsv".to_string()], tier);
            for c in ["abi-gen-check", "headers-gen-check", "stubs"] {
                assert!(s.gen_prechecks.contains(c), "{tier:?}: {c}: {:?}", s.gen_prechecks);
            }
            assert!(!s.no_escalation(), "{tier:?}: still FULL");
        }
        for f in ["docs/plants.md", "crates/core/src/string/strlen.rs", "xtask/src/abi.rs"] {
            let (_, s) = sel(&[f]);
            assert!(s.gen_prechecks.is_empty(), "{f}: {:?}", s.gen_prechecks);
        }
    }

    // no spec clause: HANDBACK-INLOOP-CHECKS. Every generator's inputs and outputs select its own check (directory
    // entries by prefix, the stub files by their name pattern), so the direct tier shows a stale generated file before
    // the hand-back; a path that is neither selects none.
    #[test]
    fn generator_inputs_and_outputs_select_their_checks() {
        let cases: &[(&str, &[&str])] = &[
            ("spec/abi/langinfo.tsv", &["locale-gen-check"]),
            ("spec/abi/prototypes.tsv", &["headers-gen-check", "compat-gen-check", "math-gen-check"]),
            ("spec/abi/native.tsv", &["native-gen-check"]),
            ("headers/stdio.h.in", &["headers-gen-check"]),
            ("libc-include/stdio.h", &["headers-gen-check"]),
            ("crates/abi/src/layout.rs", &["abi-gen-check"]),
            ("spec/unicode/15.1.0/UnicodeData.txt", &["unicode-gen-check"]),
            ("crates/core/src/unicode/tables.rs", &["unicode-gen-check"]),
            ("spec/encoding/whatwg/index-jis0208.txt", &["encodings-gen-check"]),
            ("csys/syscalls.tsv", &["csys-gen-check"]),
            ("csys/src/sys/file.c", &["csys-gen-check"]),
            ("crates/boundary/src/posix/s10_math.tsv", &["math-gen-check"]),
            ("crates/boundary/src/native/mod.rs", &["native-gen-check"]),
            ("csys/src/machine/compat_aliases.S", &["compat-gen-check"]),
            ("glibc-functional-spec.md", &["stubs"]),
            ("crates/core/tests/s07_string_clauses.rs", &["stubs"]),
            ("crates/boundary/tests/s10_math_symbols.rs", &["stubs"]),
        ];
        for (f, want) in cases {
            let got = gen_prechecks_for(f);
            for w in *want {
                assert!(got.contains(w), "{f}: {w} not in {got:?}");
            }
        }
        for f in ["spec/abi.md", "headers.md", "csys/src/sysdeps.c", "crates/core/tests/strlen.rs", "crates/core/tests/sx7_clauses.rs", "crates/core/tests/sub/s07_x_clauses.rs", "crates/boundary/src/nr.rs.bak"] {
            assert!(gen_prechecks_for(f).is_empty(), "{f}: {:?}", gen_prechecks_for(f));
        }
        // Every name is a step main.rs's `cheap_step` knows.
        for (p, checks) in GEN_PRECHECKS {
            for c in *checks {
                assert!(crate::precheck::CHEAP_STEPS.contains(c), "{p}: {c}");
            }
        }
    }

    // no spec clause: HANDBACK-INLOOP-CHECKS. A selection that escalates to FULL runs every cheap FULL step first,
    // `stubs` first; one that does not runs only what its files selected; `--only` runs none.
    #[test]
    fn escalated_selection_runs_every_cheap_step_first() {
        let mut s = Selection { full: vec!["test".into()], ..Selection::default() };
        assert_eq!(prechecks(&s), crate::precheck::CHEAP_STEPS, "escalated: all, in order");
        s.full.clear();
        assert!(prechecks(&s).is_empty(), "nothing selected");
        s.gen_prechecks = ["stubs".to_string(), "headers-gen-check".to_string()].into();
        assert_eq!(prechecks(&s), ["stubs", "headers-gen-check"], "selected only, in CHEAP_STEPS order");
        s.only = true;
        s.full.push("x".into());
        assert!(prechecks(&s).is_empty(), "--only runs no precheck");
    }

    // no spec clause (TOOLING-PAPERCUTS, audit item 9): an escalated FULL run runs each cheap step once, as a
    // precheck: no second `stubs`, and `cargo xtask test` is told to skip them; a run without those prechecks
    // (--only) keeps both, so nothing goes unchecked
    #[test]
    fn escalated_full_run_does_not_repeat_the_cheap_steps() {
        let mut s = Selection { full: vec!["test".into()], ..Selection::default() };
        assert_eq!(full_steps(&s), (false, vec!["cargo", "xtask", "test", crate::precheck::CHEAP_DONE]));
        s.only = true;
        assert_eq!(full_steps(&s), (true, vec!["cargo", "xtask", "test"]));
    }

    // no spec clause: HEADERS-ABI-REGEN. The prechecks really run the generators' checks: green on this (consistent)
    // tree, red on a tree whose tables are missing; the red ones are named.
    #[test]
    fn generator_prechecks_run_the_checks() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().expect("workspace root");
        let empty = std::env::temp_dir().join(format!("xtask-gen-precheck-{}", std::process::id()));
        fs::create_dir_all(&empty).unwrap();
        let log = empty.join("affected.log");
        let mut s = Selection::default();
        assert!(run_gen_prechecks(&empty, &log, &s).is_empty(), "no precheck selected: nothing to fail");
        for c in ["abi-gen-check", "headers-gen-check"] {
            s.gen_prechecks = [c.to_string()].into();
            assert!(run_gen_prechecks(root, &log, &s).is_empty(), "{c} on the consistent tree");
            assert_eq!(run_gen_prechecks(&empty, &log, &s), [c], "{c} on a tree without spec/abi");
            assert_eq!(run_prechecks_or_stop(root, &log, &s), Ok(()), "{c}: green, the run goes on");
            assert_eq!(run_prechecks_or_stop(&empty, &log, &s), Err(format!("a generator precheck failed: {c}")), "{c}: red stops the run");
        }
        assert_eq!(run_prechecks_or_stop(&empty, &log, &Selection::default()), Ok(()), "nothing selected");
        let _ = fs::remove_dir_all(&empty);
    }

    #[test]
    fn header_change_maps_to_users_or_escalates_and_k5_always_runs() {
        let (_, s) = sel(&["csys/include/niji_csys.h"]);
        assert!(!s.no_escalation() && s.k5, "no diff available: FULL, K5 flagged");
        let (_, s) = sel(&["crates/boundary/src/ffi.rs"]);
        assert!(s.k5, "ffi.rs changed: K5");
        let (_, s) = sel(&["csys/src/machine/new_file.S"]);
        assert!(s.k5, "csys/src/machine changed: K5");
        let (_, s) = sel(&["crates/core/src/lib.rs"]);
        assert!(!s.k5, "unrelated change: no K5");
        // With a diff: some symbol defined by an assembly source and used by Rust maps; a struct line does not.
        let mut probe = Repo::load(&root());
        let syms: Vec<String> = probe.csys_refs.keys().filter(|k| k.starts_with("niji_")).cloned().collect();
        let mut mapped = false;
        for sym in &syms {
            probe.hdr_diff = Some(format!("diff --git a/csys/include/niji_csys.h b/csys/include/niji_csys.h\n+void {sym}(void);\n"));
            let mut sel = Selection::default();
            if header_map(&probe, "csys/include/niji_csys.h", &mut sel) {
                // A user of the symbol may itself escalate (csys_user follows it as a changed file): try the next one.
                if sel.no_escalation() && !sel.clippy.is_empty() {
                    mapped = true;
                    break;
                }
            }
        }
        assert!(mapped, "no csys symbol maps (the rule never fires)");
        probe.hdr_diff = Some("diff --git a/csys/include/niji_csys.h b/csys/include/niji_csys.h\n+struct niji_s {\n".into());
        assert!(!header_map(&probe, "csys/include/niji_csys.h", &mut Selection::default()));
    }

    fn sel(files: &[&str]) -> (&'static Repo, Selection) {
        let repo = repo();
        let s = select(repo, &files.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        (repo, s)
    }

    fn has_test(s: &Selection, name: &str) -> bool {
        s.tests.keys().any(|(_, t)| t == name)
    }

    // XTASK-AFFECTED-LAYOUT, no spec clause: the start-up layout tests measure the whole static image, so every change
    // linked into libc.a selects them in the direct and wide tiers (a libm change moved start-up pages and its own
    // gate never ran them, CI trains 582/583); code built only into ld.so, a docs change and another crate's test do not.
    #[test]
    fn image_changes_select_the_start_up_layout_tests() {
        // RESTRICTED-ENV: the image-wide tests (the sandbox tier) go with them, the direct tier included.
        let state = |s: &Selection| LAYOUT_TESTS.iter().chain(IMAGE_WIDE_TESTS).map(|(k, t)| s.tests.contains_key(&(k.to_string(), t.to_string()))).collect::<Vec<_>>();
        for tier in [Tier::Direct, Tier::Wide] {
            for f in ["crates/math/src/classify.rs", "crates/math/src/coeffs/trig.rs", "crates/ld/src/map.rs", "crates/kernel/src/fd.rs", "csys/src/machine/barrier.S", "crates/boundary/src/posix/s10_math.tsv"] {
                let s = select_tier(repo(), &[f.to_string()], tier);
                assert!(state(&s).iter().all(|&b| b), "{f} ({tier:?}) is linked into libc.a: the start-up layout tests must run: {:?}", s.tests.keys().collect::<Vec<_>>());
            }
        }
        // The direct tier (the default gate, and CI's attribution): the wide tier's own rule 4 still selects every
        // target that carries no section, the layout tests among them, for any boundary change.
        {
            let tier = Tier::Direct;
            for f in ["crates/boundary/src/ld.rs", "crates/boundary/src/ld/link.rs", "crates/boundary/src/arch/mod.rs", "docs/benchmarks.md", "crates/math/tests/fast64.rs", "crates/native/src/aio.rs"] {
                let s = select_tier(repo(), &[f.to_string()], tier);
                assert!(state(&s).iter().all(|&b| !b), "{f} ({tier:?}) cannot reach libc.a: no start-up layout test: {:?}", state(&s));
            }
        }
    }

    // XTASK-AFFECTED-LAYOUT, no spec clause: the image model follows the manifests (normal dependencies only, the
    // libc product's features), and the list of layout tests names real targets and every products test that counts
    // a static program's page faults (a new fault bound left out of the list would go unselected again).
    #[test]
    fn image_model_and_layout_test_list_follow_the_tree() {
        let r = repo();
        for d in ["crates/boundary", "crates/math", "crates/ld", "crates/core", "crates/kernel", "crates/mem"] {
            assert!(r.image.dirs.contains(d), "{d} is linked into libc.a: {:?}", r.image.dirs);
        }
        for d in ["crates/native", "crates/mathtools", "crates/spectest", "xtask"] {
            assert!(!r.image.dirs.contains(d), "{d} is not linked into libc.a");
        }
        assert!(r.image.off.contains(&("niji-boundary".into(), "ld".into())) && !r.image.off.contains(&("niji-boundary".into(), "runtime".into())), "{:?}", r.image.off);
        for (k, t) in LAYOUT_TESTS {
            assert!(r.targets.iter().any(|x| x.krate == *k && x.name == *t && x.products), "{k}::{t} is no products test target");
        }
        // The ld tests that run the built `ld.so` from the products directory use the products
        // (TB-FOREIGN-SAFETY-6: a plant in ld.rs was tested against an unmutated `ld.so`).
        for t in ["tls", "ldso_run", "ldso_link", "init_order", "map", "search_cache"] {
            assert_eq!(r.test_uses_products(Some("niji-ld"), t), Some(true), "niji-ld::{t} runs the built ld.so");
        }
        for t in r.targets.iter().filter(|t| t.products && t.text[..t.own].contains("minflt") && t.text[..t.own].contains("-static")) {
            assert!(LAYOUT_TESTS.contains(&(t.krate.as_str(), t.name.as_str())), "{}::{} counts a static program's faults: add it to LAYOUT_TESTS", t.krate, t.name);
        }
        let deps = link_deps("[dependencies]\na = { path = \"../a\", default-features = false, features = [\"x\", \"y\"] }\nb = { workspace = true }\n[dev-dependencies]\nc = \"1\"\n[target.'cfg(unix)'.dependencies]\nd = \"1\"\n");
        assert_eq!(deps.get("a"), Some(&Some(["x".to_string(), "y".to_string()].into())));
        assert_eq!((deps.get("b"), deps.contains_key("c"), deps.contains_key("d")), (Some(&None), false, true));
        assert_eq!(features_on("[features]\nruntime = [\"export\"]\nselftest = [\"niji/selftest\"]\n", &["runtime".to_string()].into()), ["default", "export", "runtime"].iter().map(|s| s.to_string()).collect());
        assert_eq!(feature_gated_modules("#[cfg(feature = \"ld\")]\npub mod ld;\n#[cfg(any(feature = \"ld\"))]\nmod a;\nmod b;\n"), vec![("ld".to_string(), "ld".to_string())]);
    }

    // XTASK-AFFECTED-LOADER, no spec clause: niji-math's tests take boundary with `selftest` only, and boundary uses
    // niji-ld only in modules the libc and ld.so products build (`bootstrap`, `ld`, `arch`), so a loader change does
    // not select niji-math's suites (DL-INIT-ORDER-2's gate ran them for 2203 s); the loader's own tests, boundary's,
    // the conformance programs and the start-up layout tests still run. A math change, and a change to niji-rt
    // (which both the loader and niji-math link), still select niji-math.
    #[test]
    fn a_loader_change_does_not_select_the_math_suites() {
        // niji-math's own suites, and its products tests, now modules of the math area of niji-products.
        let math = |s: &Selection| {
            s.tests.keys().any(|(k, t)| k == "niji-math" || (k == crate::products_area::PACKAGE && crate::products_area::area_of(t) == Some("math"))) || s.libs.contains_key("niji-math")
        };
        for tier in [Tier::Direct, Tier::Wide] {
            for f in ["crates/ld/src/lib.rs", "crates/ld/src/init.rs", "crates/ld/src/boot.rs"] {
                let s = select_tier(repo(), &[f.to_string()], tier);
                assert!(s.no_escalation() && !math(&s), "{f} ({tier:?}) is loader code: no niji-math suite: {:?} {:?}", s.libs.keys().collect::<Vec<_>>(), s.tests.keys().filter(|(k, _)| k == "niji-math" || k == crate::products_area::PACKAGE).collect::<Vec<_>>());
            }
            let s = select_tier(repo(), &["crates/ld/src/lib.rs".to_string()], tier);
            assert!(s.tests.keys().any(|(k, _)| k == "niji-ld") && s.libs.contains_key("niji-boundary") && s.conf.len() == repo().conf.len() && has_test(&s, LAYOUT_TESTS[0].1), "{tier:?}: the loader's own tests, boundary's, every conformance program and the layout tests: {:?}", s.tests.keys().collect::<Vec<_>>());
            for f in ["crates/math/src/lib.rs", "crates/rt/src/lib.rs"] {
                let s = select_tier(repo(), &[f.to_string()], tier);
                assert!(math(&s) && s.tests.keys().any(|(k, t)| k == crate::products_area::PACKAGE && t == "elem_products"), "{f} ({tier:?}): niji-math's suites run");
            }
            let s = select_tier(repo(), &["crates/rt/src/lib.rs".to_string()], tier);
            assert!(s.tests.keys().any(|(k, _)| k == "niji-ld"), "niji-rt ({tier:?}): the loader's suites run too");
        }
        let r = repo();
        assert!(r.dependents("niji-ld").contains("niji-boundary") && !r.dependents("niji-ld").contains("niji-math"), "{:?}", r.dependents("niji-ld"));
        // AFFECTED-SELECTION-FOLLOWUPS red-before-green: a module only ld.so compiles (boundary's `ld`, `arch`) selects
        // the niji-ld tests that run the built ld.so, in both tiers; before, `ld/exec_stack.rs` selected none of them.
        // Boundary's other product-only modules (`selftest`, `ldconfig`, `localedef`) are not ld.so's.
        let key = |m: &str| ("niji-boundary".to_string(), m.to_string());
        assert!(r.image.ldso.contains(&key("ld")) && r.image.ldso.contains(&key("arch")), "{:?}", r.image.ldso);
        assert!(["selftest", "ldconfig", "localedef", "bootstrap", "runtime"].iter().all(|m| !r.image.ldso.contains(&key(m))), "{:?}", r.image.ldso);
        let ldso: BTreeSet<_> = r.targets.iter().filter(|t| t.krate == "niji-ld" && t.products).map(|t| ("niji-ld".to_string(), t.name.clone())).collect();
        assert!(ldso.contains(&("niji-ld".to_string(), "exec_stack".to_string())) && ldso.len() >= 20, "{ldso:?}");
        for tier in [Tier::Direct, Tier::Wide] {
            for f in ["crates/boundary/src/ld/exec_stack.rs", "crates/boundary/src/ld/entry.rs", "crates/boundary/src/arch/mod.rs"] {
                let s = select_tier(r, &[f.to_string()], tier);
                assert!(ldso.iter().all(|k| s.tests.contains_key(k)), "{f} ({tier:?}): {:?}", ldso.difference(&s.tests.keys().cloned().collect()).collect::<Vec<_>>());
            }
            let s = select_tier(r, &["crates/boundary/src/selftest.rs".to_string()], tier);
            assert!(!s.tests.keys().any(|(k, _)| k == "niji-ld"), "selftest ({tier:?}) is not in ld.so: {:?}", s.tests.keys().filter(|(k, _)| k == "niji-ld").collect::<Vec<_>>());
        }
        let gates = module_gates("#[cfg(any(feature = \"runtime\", feature = \"ld\"))]\nmod bootstrap;\n#[cfg(feature = \"ld\")]\npub mod ld;\n#[cfg(not(feature = \"x\"))]\nmod a;\n#[cfg(test)]\nmod b;\nmod c;\n");
        assert_eq!(gates, vec![(["ld".to_string(), "runtime".to_string()].into(), "bootstrap".to_string()), (["ld".to_string()].into(), "ld".to_string())]);
        let ws = dep_edges("[workspace.dependencies]\nb = { path = \"b\" }\n", "workspace.dependencies", None);
        let dev = dep_edges("[dev-dependencies]\nb = { workspace = true, features = [\"t\"] }\nu = { workspace = true }\n[dependencies]\nn = \"1\"\n", "dev-dependencies", Some(&ws));
        assert_eq!((dev.get("b"), dev.get("u"), dev.contains_key("n")), (Some(&Some(["t".to_string()].into())), Some(&None), false));
    }

    #[test]
    fn model_has_the_workspace() {
        let repo = repo();
        assert!(repo.crates.iter().any(|c| c.name == "niji-boundary"));
        assert!(repo.dependents("niji").contains("niji-boundary"), "boundary depends on core");
        assert!(repo.dependents("niji").contains("niji"), "a crate depends on itself here");
        assert!(repo.dependents("niji-kernel").contains("niji-math") || repo.dependents("niji-kernel").contains("niji-boundary"));
        assert!(repo.targets.len() > 100 && repo.conf.len() > 50, "{} targets, {} conformance", repo.targets.len(), repo.conf.len());
    }

    #[test]
    fn escalations() {
        for f in [
            "csys/src/x.c",
            "crates/abi/src/lib.rs",
            "Cargo.toml",
            "Cargo.lock",
            "crates/core/Cargo.toml",
            "crates/boundary/build.rs",
            "rust-toolchain.toml",
            "xtask/src/main.rs",
            "xtask/src/trace.rs",
            "spec/clauses.tsv",
            "spec/abi/layouts.tsv",
            "include/niji/native.h",
            "crates/core/src/unicode/tables.rs",
            // XTASK-AFFECTED-MATH(-2): the math generated files outside the mapped set still escalate.
            "crates/math/fits/fast32_tables_gen.py",
            "crates/math/fits/sub/x.fit",
            "crates/math/fits/removed_in_this_change.fit",
            "crates/mathtools/src/sub/tables.rs",
            "crates/math/src/coeffs/sub/x.rs",
            "csys/src/adapter/math_libm.h",
            "csys/src/adapter/other.c",
            "crates/core/src/foo_gen.rs",
            "crates/libc-so/src/lib.rs",
            "scripts/anything.sh",
            "somewhere/unknown.bin",
        ] {
            let (_, s) = sel(&[f]);
            assert!(!s.no_escalation(), "{f} must escalate to full");
        }
    }

    // XTASK-AFFECTED-MATH (ruling #3188), no spec clause: a change of the math export wiring or of a generated
    // coefficient file selects the math export tests and the generator's check, not FULL, in the direct and wide tiers.
    #[test]
    fn math_wiring_and_coefficients_select_the_math_suites_not_full() {
        let math_set: &[(&str, &str)] = &[
            ("niji-boundary", "s10_math_symbols"),
            ("niji-boundary", "math_fma_paths"),
            ("niji-boundary", "libm_fma_select"),
            ("niji-math", "s10_math_clauses"),
            (crate::products_area::PACKAGE, "special_products"),
            (crate::products_area::PACKAGE, "elem_products"),
            ("niji-math", "fast64"),
        ];
        for (f, cmd) in [
            (MATH_TSV, "math-gen --check"),
            (MATH_GEN, "math-gen --check"),
            ("csys/src/adapter/math_libm.c", "math-gen --check"),
            ("crates/math/src/coeffs/trig.rs", "tables --check"),
            ("crates/math/src/coeffs/fast32_sin.rs", "tables --check"),
        ] {
            for tier in [Tier::Direct, Tier::Wide] {
                let s = select_tier(repo(), &[f.to_string()], tier);
                assert!(s.no_escalation(), "{f} ({tier:?}) must not escalate: {:?}", s.full);
                assert!(s.xtask_cmds.contains(cmd), "{f} ({tier:?}): `cargo xtask {cmd}` not selected: {:?}", s.xtask_cmds);
                for (c, t) in math_set {
                    assert!(s.tests.contains_key(&(c.to_string(), t.to_string())), "{f} ({tier:?}): {c}::{t} not selected");
                }
                // Every niji-math suite, and every target whose own source names the math exports or libm.
                for t in repo().targets.iter().filter(|t| {
                    let own = &t.text[..t.own.min(t.text.len())];
                    t.krate == MATH_CRATE || own.contains("s10_math") || own.contains("libm")
                }) {
                    assert!(s.tests.contains_key(&(t.krate.clone(), t.name.clone())), "{f} ({tier:?}): {}::{} not selected", t.krate, t.name);
                }
                assert!(s.libs.contains_key("niji-boundary") && s.libs.contains_key("niji-math"), "{f} ({tier:?}): unit tests {:?}", s.libs.keys());
                // Targeted, not everything: a test of another section stays out.
                assert!(!s.tests.contains_key(&("niji-core".to_string(), "s04_strings_clauses".to_string())), "{f} ({tier:?}) selected a string test");
            }
        }
        // The coefficient family's users come from the `coeffs` module: its one-hop users' targets are a subset.
        let c = select_tier(repo(), &["crates/math/src/coeffs/trig.rs".to_string()], Tier::Direct);
        let m = select_tier(repo(), &["crates/math/src/coeffs.rs".to_string()], Tier::Direct);
        for k in m.tests.keys() {
            assert!(c.tests.contains_key(k), "coeffs/trig.rs misses {k:?}, which a change of coeffs.rs selects");
        }
    }

    // D-X.39, no spec clause: each generator input under crates/mathtools/src/ selects its own mapping and the
    // check of every generated set it feeds (remez: all fits in one `remez --check`; tables: `tables --check` and
    // `kernel-index --check`); the comparison tool's sources select neither. Not FULL, in the direct and wide tiers.
    #[test]
    fn mathtools_generator_inputs_select_their_checks() {
        let all_fits = format!("remez --check {}", repo().fits.iter().map(String::as_str).collect::<Vec<_>>().join(" "));
        assert!(repo().fits.len() > 1, "the fit files of the tree: {:?}", repo().fits);
        let both: &[&str] = &[&all_fits, "tables --check", "kernel-index --check"];
        let remez: &[&str] = &[&all_fits];
        let tables: &[&str] = &["tables --check", "kernel-index --check"];
        let cases: &[(&str, &[&str])] = &[
            ("crates/mathtools/src/remez.rs", remez),
            ("crates/mathtools/src/bin/remez.rs", remez),
            ("crates/mathtools/src/bessel_tables.rs", tables),
            ("crates/mathtools/src/gamma_tables.rs", tables),
            ("crates/mathtools/src/special_tables.rs", tables),
            ("crates/mathtools/src/bin/tables.rs", tables),
            ("crates/mathtools/src/lib.rs", both),
            ("crates/mathtools/src/mp/func.rs", both),
            ("crates/mathtools/src/mp/nat.rs", both),
            ("crates/mathtools/src/cmp.rs", &[]),
            ("crates/mathtools/src/cplx.rs", &[]),
            ("crates/mathtools/src/bin/mathcmp.rs", &[]),
        ];
        for tier in [Tier::Direct, Tier::Wide] {
            for (f, want) in cases {
                assert!(root().join(f).is_file(), "{f} is not in the tree");
                let s = select_tier(repo(), &[f.to_string()], tier);
                assert!(s.no_escalation(), "{f} ({tier:?}) must not escalate: {:?}", s.full);
                assert!(s.libs.contains_key("niji-mathtools"), "{f} ({tier:?}): its own unit tests {:?}", s.libs.keys());
                let checks: BTreeSet<&str> = s.xtask_cmds.iter().map(String::as_str).filter(|c| c.starts_with("remez") || c.starts_with("tables") || c.starts_with("kernel-index")).collect();
                assert_eq!(checks, want.iter().copied().collect::<BTreeSet<_>>(), "{f} ({tier:?})");
            }
        }
    }

    // XTASK-AFFECTED-MATH-2 (ruling #3204), no spec clause: a fit file selects its family's math set (everything its
    // generated coefficient file selects) plus `remez --check <fit>`; the tables generator selects its own mapping as a
    // niji-mathtools source, the whole math set, `tables --check` and `kernel-index --check`. Not FULL, in the direct
    // and wide tiers.
    #[test]
    fn math_fits_and_tables_generator_select_the_math_set_not_full() {
        let fit = "crates/math/fits/fast32_sin.fit";
        assert!(repo().fits.contains(fit), "the fit files of the tree: {:?}", repo().fits);
        for tier in [Tier::Direct, Tier::Wide] {
            let coeffs = select_tier(repo(), &["crates/math/src/coeffs/fast32_sin.rs".to_string()], tier);
            for (f, cmds) in [
                (fit, &["remez --check crates/math/fits/fast32_sin.fit", "tables --check"][..]),
                (MATH_TABLES_GEN, &["tables --check", "kernel-index --check"][..]),
            ] {
                let s = select_tier(repo(), &[f.to_string()], tier);
                assert!(s.no_escalation(), "{f} ({tier:?}) must not escalate: {:?}", s.full);
                for cmd in cmds {
                    assert!(s.xtask_cmds.contains(*cmd), "{f} ({tier:?}): `cargo xtask {cmd}` not selected: {:?}", s.xtask_cmds);
                }
                // Everything the family's coefficient file selects (the math export suites, every niji-math suite).
                for k in coeffs.tests.keys() {
                    assert!(s.tests.contains_key(k), "{f} ({tier:?}) misses {k:?}, which coeffs/fast32_sin.rs selects");
                }
                for k in coeffs.libs.keys().chain(coeffs.clippy.keys()) {
                    assert!(s.libs.contains_key(k) || s.clippy.contains_key(k), "{f} ({tier:?}) misses the crate {k}");
                }
                assert!(!s.tests.contains_key(&("niji-core".to_string(), "s04_strings_clauses".to_string())), "{f} ({tier:?}) selected a string test");
            }
            // The generator is also a niji-mathtools source: its own crate's unit tests and its ordinary mapping.
            let s = select_tier(repo(), &[MATH_TABLES_GEN.to_string()], tier);
            assert!(s.libs.contains_key("niji-mathtools"), "{MATH_TABLES_GEN} ({tier:?}): unit tests {:?}", s.libs.keys());
            let mut own = Selection { direct: tier == Tier::Direct, ..Selection::default() };
            ordinary_mapping(repo(), MATH_TABLES_GEN, &mut own);
            assert!(own.libs.contains_key("niji-mathtools"), "the ordinary mapping of {MATH_TABLES_GEN} ({tier:?}): {:?}", own.libs.keys());
            for k in own.libs.keys() {
                assert!(s.libs.contains_key(k), "{MATH_TABLES_GEN} ({tier:?}) misses the unit tests of {k} of its own mapping");
            }
            for k in own.tests.keys() {
                assert!(s.tests.contains_key(k), "{MATH_TABLES_GEN} ({tier:?}) misses {k:?} of its own mapping");
            }
            for k in own.conf.keys() {
                assert!(s.conf.contains_key(k), "{MATH_TABLES_GEN} ({tier:?}) misses the program {k} of its own mapping");
            }
        }
    }

    // TS-2b: the exact output of an empty nextest run, as `cargo xtask nextest -p niji-ld` prints it.
    const NO_TESTS: &str = "== test -p niji-ld\n    Finished `test` profile [unoptimized + debuginfo] target(s) in 0.69s\n────────────\n Nextest run ID fcec0948 with nextest profile: default\n    Starting 0 tests across 1 binary\n────────────\n     Summary [   0.000s] 0 tests run: 0 passed, 0 skipped\nerror: no tests to run\n(hint: use `--no-tests` to customize)\ntest result: FAILED. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.000s (nextest)\nxtask nextest: cd \"/h/w/b\" && \"cargo\" \"nextest\" \"run\" \"-p\" \"niji-ld\" failed: exit status: 4\n";

    #[test]
    fn an_empty_selection_is_a_skip_and_a_real_failure_is_not() {
        assert!(no_tests_only(NO_TESTS));
        assert_eq!(classify_step(false, NO_TESTS, true), Outcome::Skipped);
        assert_eq!(classify_step(false, NO_TESTS, false), Outcome::Failed, "only test steps may skip");
        assert_eq!(classify_step(true, "", true), Outcome::Ok);
        // A failed test, a build error, another exit status, and a bare empty-summary line are all FAILED.
        let failed_test = "     Summary [1s] 3 tests run: 2 passed, 1 failed, 0 skipped\n---- x::y stdout ----\ntest result: FAILED. 2 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out\nxtask nextest: cmd failed: exit status: 100\n";
        assert_eq!(classify_step(false, failed_test, true), Outcome::Failed);
        let build = "error[E0425]: cannot find value `x`\nerror: could not compile `niji-ld`\nxtask nextest: cmd failed: exit status: 101\n";
        assert_eq!(classify_step(false, build, true), Outcome::Failed);
        let zero_only = "test result: FAILED. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in ?s (nextest: no summary line - the run did not finish)\nxtask nextest: cmd failed: exit status: 101\n";
        assert_eq!(classify_step(false, zero_only, true), Outcome::Failed, "0 passed / 0 failed is not the message");
        assert_eq!(classify_step(false, &NO_TESTS.replace("exit status: 4", "exit status: 101"), true), Outcome::Failed);
        assert_eq!(classify_step(false, &format!("error: linker failed\n{NO_TESTS}"), true), Outcome::Failed, "another error line wins");
        assert_eq!(classify_step(false, "", true), Outcome::Failed, "no output is a failure");
    }

    #[test]
    fn a_skipped_step_is_counted_apart_in_the_summary() {
        let relabelled = NO_TESTS.replace("error: no tests to run", "skipped: no tests to run").replace("test result: FAILED.", "no tests ran, so not a suite result:").replace("xtask nextest:", "xtask nextest (skipped):");
        let log = format!("test result: ok. 10 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out\n{relabelled}");
        let s = summary(&log);
        assert!(s.starts_with("suites: 1 (1 ok, 0 failed, 1 skipped); tests: 10 passed, 0 failed, 0 ignored"), "{s}");
        assert!(!s.contains("FAILED") && !s.contains("error"), "{s}");
    }

    // AFF-OWNER: whatever the module graph reaches, the suite of the crate that owns a changed source file runs.
    #[test]
    fn the_owning_crates_suite_is_always_selected() {
        let r = repo();
        let mut checked = 0;
        for c in r.crates.iter().filter(|c| c.dir != "xtask") {
            // The top-level files of each crate's src (one per module): the cheapest sweep that still reaches the
            // re-exported-module case (a `crates/core/src/error.rs` change handed to `wide` of another crate).
            let files: Vec<PathBuf> = sorted_dir(&root().join(&c.dir).join("src")).into_iter().filter(|p| p.extension().is_some_and(|e| e == "rs")).collect();
            for f in &files {
                let rel = f.strip_prefix(root()).unwrap_or(f).to_string_lossy().replace('\\', "/");
                let s = select(r, std::slice::from_ref(&rel));
                if s.no_escalation() {
                    assert!(s.libs.contains_key(&c.name) || s.tests.keys().any(|(k, _)| *k == c.name), "{rel}: no suite of its crate `{}` selected: {s:?}", c.name);
                    checked += 1;
                }
            }
        }
        assert!(checked > 20, "the sweep checked only {checked} files");
    }

    #[test]
    fn docs_only_runs_no_tests() {
        for f in ["docs/differences-from-glibc.md", "plan/05.md", "handoff/process.md", "README.md", "spec/behaviour/x.md", "handoff/reports/PR-4.json", "tools/prof/prof.sh"] {
            let (_, s) = sel(&[f]);
            assert!(s.no_escalation() && s.tests.is_empty() && s.conf.is_empty() && s.libs.is_empty() && s.clippy.is_empty(), "{f}: {s:?}");
        }
    }

    // WEBSITE-LIBNIJI-ORG (D-X.187); no spec clause. A file of the site's sources is docs: no escalation, no tests, no
    // xtask tests, and the site's own check beside `static`, in the direct and wide tiers. A docs change does not
    // select the site's check (docs_paths_select_static_only). Paths are built at run time so this text names none.
    #[test]
    fn website_paths_select_the_site_check_only() {
        let files = ["build.py", "test_build.py", "static/style.css", "pages/home.html", "made-up/new.md"].map(|f| format!("{}/{f}", "website"));
        for f in files.iter().map(String::as_str) {
            for t in [Tier::Direct, Tier::Wide] {
                let s = tier(&[f], t);
                assert!(s.no_escalation() && s.tests.is_empty() && s.conf.is_empty() && s.libs.is_empty() && s.clippy.is_empty() && !s.xtask_tests, "{f} ({t:?}): {s:?}");
                assert_eq!(s.xtask_cmds, BTreeSet::from(["static".to_string(), "website".to_string()]), "{f} ({t:?})");
            }
        }
    }

    // XTASK-AFFECTED-DOCS-PATHS (D-X.35); no spec clause. A results table alone: `cargo xtask static`, no tests, in
    // every tier but full (it used to escalate: "not a path the selection knows"). Paths are built at run time so this
    // test's own text does not name them.
    #[test]
    fn docs_paths_select_static_only() {
        let made_up = ["results", "spec/security", "spec"].map(|d| format!("{d}/{}.md", "docs-paths-made-up"));
        for f in made_up.iter().map(String::as_str).chain(["results/timing-sweep-1105.md", "spec/ERRATA.md", "docs/benchmarks.md"]) {
            for t in [Tier::Direct, Tier::Wide] {
                let s = tier(&[f], t);
                assert!(s.no_escalation() && s.tests.is_empty() && s.conf.is_empty() && s.libs.is_empty() && s.clippy.is_empty() && !s.xtask_tests, "{f} ({t:?}): {s:?}");
                assert_eq!(s.xtask_cmds, BTreeSet::from(["static".to_string()]), "{f} ({t:?})");
            }
        }
        // A path cited only in comments (the tests that cite the threat model) is no read.
        let s = tier(&["spec/security/threat-model.md"], Tier::Direct);
        assert!(s.tests.is_empty() && s.libs.is_empty() && !s.xtask_tests, "{s:?}");
    }

    // XTASK-AFFECTED-DOCS-PATHS; no spec clause. A docs file that code reads selects its readers and nothing wider.
    #[test]
    fn docs_read_by_code_select_their_readers() {
        let has = |s: &Selection, k: &str, n: &str| s.tests.contains_key(&(k.to_string(), n.to_string()));
        for t in [Tier::Direct, Tier::Wide] {
            let s = tier(&["spec/behaviour/aio.glibc.txt"], t);
            assert!(s.no_escalation() && has(&s, "niji", "aio_products") && s.xtask_cmds.contains("static"), "{t:?}: {s:?}");
            assert!(!has(&s, crate::products_area::PACKAGE, "syslog_products"), "only the readers: {s:?}");
            // Read by a test target and by a crate's unit-test module (`pattern::regex_oracle_diff`).
            let s = tier(&["spec/behaviour/patterns.glibc.txt.gz"], t);
            assert!(has(&s, "niji", "regex_record") && has(&s, crate::products_area::PACKAGE, "patterns_products") && s.libs.contains_key("niji"), "{t:?}: {s:?}");
            // Read by this command (`Repo::load`) and no crate, so by this module's unit tests, not the whole xtask
            // suite (XTASK-DOC-READERS, D-X.219).
            let s = tier(&["docs/codemap/symbols.tsv"], t);
            assert!(s.no_escalation() && !s.xtask_tests && s.xtask_narrowed() && s.xtask_readers.units.contains_key("affected::"), "{t:?}: {s:?}");
        }
    }

    // XTASK-AFFECTED-TOOL-TESTS; no spec clause. The probe client is run by an xtask integration test that names it
    // (`xtask/tests/probe_client.rs`): a change to the client alone selects that xtask test (it selected none), not the
    // whole xtask suite (XTASK-DOC-READERS, D-X.219).
    #[test]
    fn direct_tier_tool_named_by_an_xtask_integration_test_selects_the_xtask_tests() {
        let s = tier(&["tools/probe/probe"], Tier::Direct);
        assert!(s.no_escalation() && !s.xtask_tests && s.xtask_narrowed() && s.xtask_readers.itests.contains_key("probe_client") && s.xtask_cmds.contains("static") && s.tests.is_empty() && s.libs.is_empty(), "{s:?}");
        assert!(s.notes.iter().any(|n| n.contains("xtask/tests/probe_client.rs")), "the reader is the integration test: {:?}", s.notes);
    }

    // XTASK-AFFECTED-TOOL-TESTS; no spec clause. TOOL_REACH row 1: the tools/hottext scripts no code names (a test lists
    // the directory and reads each script; runner.sh's test runs canon_host.sh) select the xtask tests, and the
    // products test that runs tools/hottext/ldso_trace.sh (which sources runner.sh and runs canon_host.sh) on a
    // prefixed interpreter (LDSO-TRACE-PREFIX); only `.sh` files directly in the directory.
    #[test]
    fn direct_tier_hottext_scripts_reached_by_listing_select_the_xtask_tests() {
        let products = (crate::products_area::PACKAGE.to_string(), "hot_text_products".to_string());
        for f in ["tools/hottext/canon_host.sh", "tools/hottext/probe_text.sh", "tools/hottext/startup_data.sh", "tools/hottext/ldso_trace.sh"] {
            let s = tier(&[f], Tier::Direct);
            assert!(s.no_escalation() && s.xtask_tests && s.tests.keys().eq([&products]), "{f}: {s:?}");
            assert!(!s.notes.iter().any(|n| n.contains("xtask (xtask/src/affected.rs)")), "this module's table is no reader: {:?}", s.notes);
        }
        for f in ["tools/hottext/faultmap.py", "tools/hottext/probes/made-up.sh"] {
            let s = tier(&[f], Tier::Direct);
            assert!(!s.xtask_tests && s.tests.is_empty() && s.libs.is_empty(), "{f}: {s:?}");
        }
    }

    // XTASK-AFFECTED-TOOL-TESTS; no spec clause. TOOL_REACH row 2: tools/deb/copyright, which system.sh stages in the
    // symbols-only run of deb_symbols_products, selects that test; the row names the file, not a prefix.
    #[test]
    fn direct_tier_deb_copyright_selects_the_deb_symbols_test() {
        let s = tier(&["tools/deb/copyright"], Tier::Direct);
        assert!(s.no_escalation() && has_test(&s, "deb_symbols_products") && !s.xtask_tests, "only the deb test, not this module's table: {s:?}");
        let s = tier(&["tools/deb/copyright.made-up"], Tier::Direct);
        assert!(!has_test(&s, "deb_symbols_products"), "{s:?}");
    }

    // RESTRICTED-ENV (D-X.240); no spec clause. TOOL_REACH row 1: a server profile or its expected calls, which the
    // sandbox tier passes to the launcher it names, selects that tier; a deeper path does not.
    #[test]
    fn direct_tier_sandbox_profiles_select_the_sandbox_tier() {
        for f in ["tools/sandbox/profiles/docker-default.txt", "tools/sandbox/profiles/docker-default.expected"] {
            let s = tier(&[f], Tier::Direct);
            assert!(s.no_escalation() && has_test(&s, "sandbox_products") && !s.xtask_tests, "{f}: only the sandbox tier: {s:?}");
        }
        let s = tier(&["tools/sandbox/profiles/made-up/x.txt"], Tier::Direct);
        assert!(!has_test(&s, "sandbox_products"), "{s:?}");
    }

    // XTASK-AFFECTED-TOOL-TESTS; no spec clause. TOOL_REACH row 3: the configuration files under tools/deb/system/,
    // which system.sh stages in the same run, select deb_symbols_products; a deeper path does not.
    #[test]
    fn direct_tier_deb_system_files_select_the_deb_symbols_test() {
        for f in ["tools/deb/system/gai.conf", "tools/deb/system/nsswitch.conf"] {
            let s = tier(&[f], Tier::Direct);
            assert!(s.no_escalation() && has_test(&s, "deb_symbols_products") && !s.xtask_tests, "{f}: only the deb test: {s:?}");
        }
        let s = tier(&["tools/deb/system/made-up/x.conf"], Tier::Direct);
        assert!(!has_test(&s, "deb_symbols_products"), "{s:?}");
    }

    // AFFECTED-PACKAGING-LD (D-X.196); no spec clause. The packages' libc.so/libm.so linker scripts under tools/deb/
    // are packaging data (#7102: they were classed a libc.a linker input): each selects the packaging checks that read
    // it, deb_manifest (lint requires every text row's file, the coexist build installs and check.sh compares it, the
    // libm.so tests read both flavours), the system ones also deb_symbols_products (its symbols-only run installs
    // libc6-dev's rows), and never the products build with the start-up layout tests or k5, in either per-fix tier.
    #[test]
    fn packaging_linker_scripts_select_the_packaging_checks_not_the_layout_tests() {
        for f in ["tools/deb/coexist/libc-so.ld", "tools/deb/coexist/libm-so.ld", "tools/deb/system/libc-so.ld", "tools/deb/system/libm-so.ld"] {
            assert!(root().join(f).is_file(), "{f}: the packaging script exists");
            assert!(matches!(classify(f), Some(Class::Docs)) && TrainClass::of(f) != TrainClass::Image, "{f}: not a link input");
            for t in [Tier::Direct, Tier::Wide] {
                let s = tier(&[f], t);
                assert!(s.no_escalation() && !s.k5 && !s.xtask_tests && has_test(&s, "deb_manifest"), "{f} ({t:?}): {s:?}");
                assert!(LAYOUT_TESTS.iter().all(|(_, n)| !has_test(&s, n)), "{f} ({t:?}): no start-up layout test: {s:?}");
                assert_eq!(has_test(&s, "deb_symbols_products"), f.starts_with("tools/deb/system/"), "{f} ({t:?}): {s:?}");
            }
        }
        // Only the scripts of the two flavour directories: a deeper file reaches nothing through the new rows.
        let s = tier(&["tools/deb/coexist/made-up/x.ld"], Tier::Direct);
        assert!(s.no_escalation() && !has_test(&s, "deb_manifest"), "{s:?}");
    }

    // AFFECTED-PACKAGING-LD (D-X.196); no spec clause. A linker script, version script or export list under crates/
    // (a product crate's, or one another crate's link would take) is still a link input of the image: it escalates,
    // and the per-fix tier runs the products build with the start-up layout tests and k5.
    #[test]
    fn a_crate_link_map_still_selects_the_start_up_layout_tests() {
        for f in ["crates/libc-so/libc.map", "crates/ld/src/ldso.lds", "crates/rt/start.ld", "crates/native/link/niji.version"] {
            assert!(matches!(classify(f), Some(Class::Full(_))) && TrainClass::of(f) == TrainClass::Image, "{f}");
            let s = tier(&[f], Tier::Direct);
            assert!(s.k5 && LAYOUT_TESTS.iter().all(|(_, n)| has_test(&s, n)), "{f}: {s:?}");
        }
    }

    // AFFECTED-PACKAGING-LD (D-X.196); no spec clause. A conformance helper's version script (HELPER-FLAGS
    // `--version-script=dlf_v1.map`) takes the helpers' rule: every conformance program, the user among them; it is not
    // a link input of the image (no escalation, no layout tests).
    #[test]
    fn a_conformance_helper_version_script_selects_the_conformance_programs() {
        let repo = repo();
        for f in ["conformance/c/helpers/dlf_v1.map", "conformance/c/helpers/dlf_v2.map"] {
            assert!(root().join(f).is_file(), "{f}: the helper file exists");
            let s = tier(&[f], Tier::Direct);
            assert!(s.no_escalation() && !s.k5 && s.conf.contains_key("s27_dlopen_failures") && s.conf.len() == repo.conf.len(), "{f}: {s:?}");
            assert!(LAYOUT_TESTS.iter().all(|(_, n)| !has_test(&s, n)), "{f}: {s:?}");
        }
    }

    // AFFECTED-PACKAGING-LD (D-X.196); no spec clause. niji-locale's `src/build.rs` is a module (`pub mod build`), not
    // a build script: it takes its crate's ordinary mapping, not the build-configuration escalation. A `build.rs` at a
    // package root still is build configuration.
    #[test]
    fn a_build_module_under_src_is_source_and_a_package_root_build_script_is_configuration() {
        let s = tier(&["crates/locale/src/build.rs"], Tier::Direct);
        assert!(s.no_escalation() && s.libs.contains_key("niji-locale"), "{s:?}");
        for f in ["crates/locale/src/build.rs", "crates/x/src/y/build.rs", "crates/x/tests/build.rs", "crates/x/examples/build.rs", "crates/x/benches/build.rs"] {
            assert!(!build_config(f), "{f}: a target's source");
        }
        for f in ["crates/boundary/build.rs", "crates/native/link/build.rs", "xtask/build.rs", "build.rs"] {
            assert!(build_config(f), "{f}: a package root's build script");
        }
        assert_eq!(TrainClass::of("crates/boundary/build.rs"), TrainClass::Config);
        assert_eq!(TrainClass::of("crates/locale/src/build.rs"), TrainClass::Unknown);
    }

    // XTASK-AFFECTED-DOCS-PATHS; no spec clause. Mixed with code: the code's selection as before, plus `static`.
    #[test]
    fn docs_mixed_with_code_select_as_before() {
        let doc = format!("results/{}.md", "docs-paths-made-up");
        assert!(!tier(&[doc.as_str(), "crates/abi/src/lib.rs"], Tier::Direct).no_escalation(), "code still escalates");
        for code in ["crates/kernel/src/lib.rs", "crates/core/tests/aio_products.rs", "conformance/c/fpu_control_own.c"] {
            for t in [Tier::Direct, Tier::Wide] {
                let (a, b) = (tier(&[code], t), tier(&[code, doc.as_str()], t));
                assert!(a.full == b.full && a.tests.keys().eq(b.tests.keys()) && a.conf.keys().eq(b.conf.keys()) && a.libs.keys().eq(b.libs.keys()) && a.xtask_tests == b.xtask_tests, "{code} ({t:?})");
                assert!(b.xtask_cmds.contains("static"), "{code} ({t:?})");
            }
        }
    }

    #[test]
    fn names_path_needs_a_quoted_path_outside_comments() {
        assert!(names_path("let p = root.join(\"spec/behaviour/a.txt\");", "spec/behaviour/a.txt"));
        assert!(names_path("include_bytes!(\"../../spec/behaviour/a.txt\")", "spec/behaviour/a.txt"));
        for no in ["//! see spec/behaviour/a.txt", "    /// \"spec/behaviour/a.txt\"", " * \"spec/behaviour/a.txt\"", "let p = \"xspec/behaviour/a.txt\";"] {
            assert!(!names_path(no, "spec/behaviour/a.txt"), "{no}");
        }
        // A top-level file: a bare name in a list is no path; a joined or `/`-prefixed one is.
        assert!(!names_path("const SKIP: &[&str] = &[\"Makefile\", \"README.md\"];", "README.md"));
        assert!(names_path("root.join(\"README.md\")", "README.md") && names_path("\"../../README.md\"", "README.md"));
    }

    #[test]
    fn xtask_and_bench_files_select_the_xtask_tests() {
        for f in ["bench/instr_limits.tsv", "bench/c/x.c", "benchmarks/a.md", "xtask/src/so.rs", "xtask/Cargo.toml"] {
            let (_, s) = sel(&[f]);
            assert!(s.xtask_tests, "{f} must select -p xtask: {s:?}");
        }
        let (_, s) = sel(&["bench/instr_limits.tsv"]);
        assert!(s.no_escalation() && s.tests.is_empty() && s.conf.is_empty(), "bench data selects only the xtask tests: {s:?}");
        assert!(!sel(&["fuzz/seeds/x"]).1.xtask_tests, "fuzz stays unselected");
    }

    // #4338: no spec clause (test-harness tooling). The fuzz workspace's manifest, lock and toolchain file never
    // escalate to FULL (the build-configuration rule must not win over `fuzz/`); they select only `fuzz-check`.
    #[test]
    fn fuzz_workspace_files_select_only_fuzz_check() {
        for f in ["fuzz/Cargo.toml", "fuzz/Cargo.lock", "fuzz/rust-toolchain.toml", "fuzz/fuzz_targets/new_target.rs"] {
            let (_, s) = sel(&[f]);
            assert!(s.no_escalation(), "{f} must not escalate to FULL: {s:?}");
            assert!(s.tests.is_empty() && s.conf.is_empty() && !s.xtask_tests, "{f} selects no tests: {s:?}");
            assert!(s.xtask_cmds.contains("fuzz-check"), "{f} must select fuzz-check: {s:?}");
        }
        assert!(!sel(&["Cargo.toml"]).1.no_escalation(), "the root manifest still escalates");
        assert!(!sel(&["validation/Cargo.toml"]).1.no_escalation(), "only fuzz/ is a separate workspace");
    }

    // XTASK-AFFECTED-RECORDS (D-X.57): no spec clause. A record, a view input or the layout manifest selects its
    // readers, never FULL and never nothing.
    #[test]
    fn records_select_the_xtask_tests_and_static_not_full() {
        let files = ["records/decisions/D-X/D-X.57.toml", "records/compat/COMPAT-1.toml", "records/saturation/x.toml", "records/views/s01.head.md", "records/views/h.tail.md", "records/views.toml"];
        for t in [Tier::Direct, Tier::Wide] {
            for f in files {
                let s = select_tier(repo(), &[f.to_string()], t);
                assert!(s.no_escalation(), "{f} ({t:?}) must not escalate: {s:?}");
                // XTASK-RECORD-READERS (D-X.209): the record readers, not the whole xtask suite.
                assert!(!s.xtask_tests && s.xtask_narrowed() && s.xtask_cmds.contains("static"), "{f} ({t:?}) must select the xtask tests that read records/ and `cargo xtask static`: {s:?}");
                for m in ["records::", "records::check::", "layout::", "compat_ids::", "trace::"] {
                    assert!(s.xtask_readers.units.contains_key(m), "{f} ({t:?}): the reader module {m} must be selected: {:?}", s.xtask_readers.units);
                }
                assert!(!s.xtask_cmds.contains(LAYOUT_CHECK) && s.conf.is_empty() && !needs_products(repo(), &s), "{f} ({t:?}): no products for a record: {s:?}");
            }
        }
    }

    // XTASK-RECORD-READERS (D-X.209): no spec clause. A record change beside a file that gives the whole xtask suite
    // keeps the whole suite (the narrowed set is not run on its own).
    #[test]
    fn a_record_beside_xtask_code_keeps_the_whole_xtask_suite() {
        let s = select_tier(repo(), &["records/compat/COMPAT-1.toml".to_string(), "xtask/src/trace.rs".to_string()], Tier::Direct);
        assert!(s.xtask_tests && !s.xtask_narrowed(), "{s:?}");
    }

    // XTASK-DOC-READERS (D-X.219): no spec clause. A doc or data file that only xtask code names selects the xtask
    // tests that read it (its reader module's unit tests), never the whole suite; beside a file that gives the whole
    // suite it keeps the whole suite; beside a record the two reader sets are joined.
    #[test]
    fn docs_read_only_by_xtask_select_their_readers_not_the_suite() {
        let cases = [("docs/RELEASE-NOTES.md", "oldname::"), ("spec/tools/table_keys.tsv", "table_keys::"), ("plan/headers-inventory.tsv", "visibility::"), ("spec/tools/header_check.py", "headers::slices::s12::")];
        for t in [Tier::Direct, Tier::Wide] {
            for (f, m) in cases {
                let s = select_tier(repo(), &[f.to_string()], t);
                assert!(s.no_escalation() && !s.xtask_tests && s.xtask_narrowed() && s.xtask_cmds.contains("static"), "{f} ({t:?}) must select its xtask readers and `cargo xtask static`, not the suite: {s:?}");
                assert!(s.xtask_readers.units.contains_key(m), "{f} ({t:?}): the reader module {m} must be selected: {:?}", s.xtask_readers.units);
            }
        }
        let s = select_tier(repo(), &["docs/RELEASE-NOTES.md".to_string(), "xtask/src/trace.rs".to_string()], Tier::Direct);
        assert!(s.xtask_tests && !s.xtask_narrowed(), "{s:?}");
        let s = select_tier(repo(), &["docs/RELEASE-NOTES.md".to_string(), "records/compat/COMPAT-1.toml".to_string()], Tier::Direct);
        for m in ["oldname::", "records::", "compat_ids::"] {
            assert!(s.xtask_narrowed() && s.xtask_readers.units.contains_key(m), "{m} must be selected for the pair: {:?}", s.xtask_readers.units);
        }
    }

    // XTASK-DOC-READERS (D-X.219): no spec clause. Over a small xtask: the reader module is selected whole, a test in
    // another module that reaches the reader through a helper and a new integration test naming the file are selected,
    // a test reaching no reader is not; a file a crate test or a crate source also names keeps the whole suite, and a
    // file whose only xtask reader has no test the scan can find keeps it too.
    #[test]
    fn a_doc_read_only_by_xtask_selects_the_scanned_readers() {
        const F: &str = "docs/doc-readers-probe.tsv";
        let mut r = Repo { hdr_diff: None, xtask_diff: None, entry_diff: None, ..Repo::load(&root()) };
        r.xtask_texts = [
            ("xtask/src/rd.rs", format!("pub fn load(root: &Path) -> String {{\n    read(root.join(\"{F}\"))\n}}\n#[cfg(test)]\nmod tests {{\n    #[test]\n    fn t() {{}}\n}}\n")),
            ("xtask/src/user.rs", "#[cfg(test)]\nmod tests {\n    #[test]\n    fn reaches() {\n        crate::rd::load(p);\n    }\n\n    #[test]\n    fn does_not() {}\n}\n".to_string()),
            ("xtask/tests/new_reader.rs", format!("#[test]\nfn reads() {{\n    let t = std::fs::read_to_string(\"../{F}\");\n}}\n")),
            ("xtask/tests/other.rs", "#[test]\nfn runs() {}\n".to_string()),
        ]
        .into_iter()
        .map(|(p, t)| (p.to_string(), t))
        .collect();
        let s = select_tier(&r, &[F.to_string()], Tier::Direct);
        assert!(!s.xtask_tests && s.xtask_narrowed(), "{s:?}");
        assert_eq!(s.xtask_readers.units.keys().collect::<Vec<_>>(), ["rd::", "user::tests::reaches"], "{s:?}");
        assert_eq!(s.xtask_readers.itests.keys().collect::<Vec<_>>(), ["new_reader"], "{s:?}");
        let mut c = Repo { xtask_texts: r.xtask_texts.clone(), ..Repo { hdr_diff: None, xtask_diff: None, entry_diff: None, ..Repo::load(&root()) } };
        c.targets[0].text.push_str(&format!("\nconst P: &str = \"{F}\";\n"));
        let s = select_tier(&c, &[F.to_string()], Tier::Direct);
        assert!(s.xtask_tests && !s.xtask_narrowed() && s.tests.contains_key(&(c.targets[0].krate.clone(), c.targets[0].name.clone())), "a crate test reads it too: {s:?}");
        let mut n = Repo { xtask_texts: r.xtask_texts.clone(), ..Repo { hdr_diff: None, xtask_diff: None, entry_diff: None, ..Repo::load(&root()) } };
        n.nodes[0].text.push_str(&format!("\nconst P: &str = \"{F}\";\n"));
        assert!(select_tier(&n, &[F.to_string()], Tier::Direct).xtask_tests, "a crate source reads it too");
        r.xtask_texts = vec![("xtask/src/main.rs".to_string(), format!("fn main() {{\n    let _ = read(\"{F}\");\n}}\n"))];
        let s = select_tier(&r, &[F.to_string()], Tier::Direct);
        assert!(s.xtask_tests && !s.xtask_narrowed(), "no test found: the whole suite: {s:?}");
    }

    // XTASK-RECORD-READERS (D-X.209): no spec clause. The reader scan over a small xtask: a module whose code reads
    // records/ is selected whole; a test elsewhere that reaches a reader through a helper (two hops, a `use` import) is
    // selected by its path; a path classifier, a same-named local item, a name inside a string and a test that reaches
    // no reader are not; an integration test running a command whose arm reads is selected, another is not.
    #[test]
    fn the_record_reader_scan_follows_helpers_and_skips_non_reads() {
        let texts: Vec<(String, String)> = [
            ("xtask/src/rd.rs", "pub fn load(root: &Path) -> String {\n    read(root.join(\"records/views.toml\"))\n}\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn t() {}\n}\n"),
            ("xtask/src/mid.rs", "use crate::rd::{load};\npub fn helper(r: &Path) -> String {\n    load(r)\n}\n"),
            ("xtask/src/user.rs", "pub fn local() {}\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn reaches() {\n        crate::mid::helper(p);\n    }\n\n    #[test]\n    fn does_not() {\n        super::local();\n    }\n}\n"),
            ("xtask/src/cls.rs", "fn is_rec(p: &str) -> bool {\n    p.starts_with(\"records/\")\n}\nconst T: [(&str, &str); 1] = [(\"records\", \"a label\")];\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn c() {\n        is_rec(\"x\");\n    }\n}\n"),
            ("xtask/src/same.rs", "fn load() {}\nconst SRC: &str = r#\"\nfn helper() { rd::load(x) }\n\"#;\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn s() {\n        load();\n    }\n}\n"),
            ("xtask/src/main.rs", "fn main() {\n    match cmd {\n        \"rd\" => rd::load(&root),\n        \"other\" => other::main(&root),\n    }\n}\n"),
            ("xtask/tests/it.rs", "#[test]\nfn runs() {\n    xtask(&[\"rd\"]);\n}\n"),
            ("xtask/tests/no.rs", "#[test]\nfn runs() {\n    xtask(&[\"other\"]);\n}\n"),
        ]
        .iter()
        .map(|(p, t)| (p.to_string(), t.to_string()))
        .collect();
        let r = record_readers(&texts);
        let units: Vec<&str> = r.units.keys().map(String::as_str).collect();
        assert_eq!(units, ["rd::", "user::tests::reaches"], "{r:?}");
        let itests: Vec<&str> = r.itests.keys().map(String::as_str).collect();
        assert_eq!(itests, ["it"], "{r:?}");
        assert!(r.units["user::tests::reaches"].contains("through mid::helper"), "the note says how: {r:?}");
    }

    // XTASK-RECORD-READERS: no spec clause. String contents are blanked at the same byte offsets.
    #[test]
    fn blank_strings_keeps_offsets_and_code() {
        let code = "let a = \"x\\\"y\"; let b = r#\"fn main() {}\n\"#; let c = '\"'; f(a)";
        let b = blank_strings(code);
        assert_eq!(b.len(), code.len());
        assert!(!b.contains("main") && !b.contains('y') && b.contains("f(a)") && b.contains('\n'), "{b:?}");
    }

    #[test]
    fn the_layout_manifest_selects_layout_check_not_full() {
        for t in [Tier::Direct, Tier::Wide] {
            let s = select_tier(repo(), &[LAYOUT_CONSUMERS[0].to_string()], t);
            assert!(s.no_escalation(), "{t:?}: must not escalate: {s:?}");
            assert!(s.xtask_cmds.contains(LAYOUT_CHECK) && needs_products(repo(), &s), "{t:?}: must run `cargo xtask {LAYOUT_CHECK}` on fresh products: {s:?}");
            assert!(s.xtask_tests && s.xtask_cmds.contains("static"), "{t:?}: must run the xtask unit tests and `cargo xtask static`: {s:?}");
        }
    }

    #[test]
    fn own_module_runs_only_xtask_tests() {
        let (_, s) = sel(&["xtask/src/affected.rs"]);
        assert!(s.no_escalation() && s.xtask_tests && s.tests.is_empty() && s.conf.is_empty());
    }

    #[test]
    fn a_test_file_selects_its_target() {
        let (_, s) = sel(&["crates/products/tests/text/printf_products.rs"]);
        assert!(s.no_escalation() && s.tests.len() == 1 && has_test(&s, "printf_products"), "{s:?}");
        assert!(s.conf.is_empty() && s.clippy.contains_key(crate::products_area::PACKAGE));
        let (_, s) = sel(&["crates/core/tests/s07_locale_clauses.rs"]);
        assert!(s.no_escalation() && s.tests.len() == 1 && has_test(&s, "s07_locale_clauses") && s.clippy.contains_key("niji"), "{s:?}");
    }

    #[test]
    fn a_support_file_selects_the_targets_that_name_it() {
        let (_, s) = sel(&["crates/core/tests/oracle/printf_diff.c"]);
        assert!(has_test(&s, "printf_products"), "{s:?}");
    }

    #[test]
    fn a_conformance_program_selects_itself_and_the_tests_naming_it() {
        let (_, s) = sel(&["conformance/c/s12_printf.c"]);
        assert!(s.conf.contains_key("s12_printf") && s.conf.len() == 1);
        assert!(has_test(&s, "s12_stdio_clauses"), "the clause test reads its output: {s:?}");
        let (repo, s) = sel(&["conformance/run.sh"]);
        assert_eq!(s.conf.len(), repo.conf.len());
        assert!(s.tests.is_empty());
    }

    #[test]
    fn root_and_infrastructure_files_are_wide() {
        for f in ["crates/core/src/lib.rs", "crates/kernel/src/lib.rs", "crates/rt/src/sync.rs", "crates/mem/src/lib.rs"] {
            let (repo, s) = sel(&[f]);
            assert!(s.no_escalation(), "{f}");
            assert_eq!(s.conf.len(), repo.conf.len(), "{f}: wide selects every conformance program");
            assert!(has_test(&s, "s12_stdio_clauses") && has_test(&s, "s05_ctype_clauses"), "{f}");
        }
    }

    /// The independent check of the three constructed cases: every test source that names the
    /// module with a plain text search is in the selection.
    fn reachers(repo: &Repo, module: &str) -> Vec<(String, String)> {
        // `module::` as a path segment of its own: `niji_locale::` names the crate niji-locale, not `locale::`.
        let pat = format!("{module}::");
        let names = |text: &str| text.match_indices(&pat).any(|(i, _)| !text[..i].chars().next_back().is_some_and(|c| c.is_alphanumeric() || c == '_'));
        repo.targets.iter().filter(|t| names(&t.text)).map(|t| (t.krate.clone(), t.name.clone())).collect()
    }

    #[test]
    fn printf_change_is_a_superset_of_the_tests_that_reach_it() {
        let (repo, s) = sel(&["crates/core/src/printf.rs"]);
        assert!(s.no_escalation());
        for k in reachers(repo, "printf") {
            assert!(s.tests.contains_key(&k), "{k:?} names printf:: but is not selected");
        }
        for t in ["printf_products", "printf_corpus_products", "s12_stdio_clauses", "s12_stdio_symbols", "stdio_products"] {
            assert!(has_test(&s, t), "{t} must be selected");
        }
        for c in ["s12_printf", "s12_symbols_printf", "s12_symbols_printf_chk"] {
            assert!(s.conf.contains_key(c), "{c} must be selected");
        }
        // Narrowing is real: other sections' clause tests and programs are left out.
        assert!(!has_test(&s, "s05_ctype_clauses") && !has_test(&s, "s18_processes_clauses"));
        assert!(!s.conf.contains_key("s18_fork") && !s.conf.contains_key("s22_cancel"));
    }

    #[test]
    fn locale_change_is_a_superset_of_the_tests_that_reach_it() {
        let (repo, s) = sel(&["crates/core/src/locale/mod.rs"]);
        assert!(s.no_escalation());
        for k in reachers(repo, "locale") {
            assert!(s.tests.contains_key(&k), "{k:?} names locale:: but is not selected");
        }
        for t in ["s07_locale_clauses", "locale_products", "locale_data"] {
            assert!(has_test(&s, t), "{t} must be selected");
        }
        assert!(s.conf.contains_key("s07_strfmon"));
    }

    #[test]
    fn csys_change_is_full() {
        let (_, s) = sel(&["csys/src/machine/x.S"]);
        // FULL runs everything; the only targets named are the start-up layout tests and the image-wide tests (rule 9:
        // csys is in libc.a).
        assert!(!s.no_escalation() && s.tests.keys().all(|(k, t)| LAYOUT_TESTS.iter().chain(IMAGE_WIDE_TESTS).any(|x| *x == (k.as_str(), t.as_str()))), "{s:?}");
    }

    #[test]
    fn csys_assembly_selects_the_users_of_its_symbols() {
        // restorer.S defines only `niji_` symbols, used by a plain function of sys.rs. (scan.S,
        // the earlier example, defines the C symbol `memchr` since MEMCHR-2: it escalates.)
        let (repo, s) = sel(&["csys/src/machine/restorer.S"]);
        assert!(s.no_escalation(), "{:?}", s.full);
        assert!(s.clippy.contains_key(CSYS_CRATE));
        assert!(s.notes.iter().any(|n| n.contains("crates/boundary/src/sys.rs")), "{:?}", s.notes);
        // Independent check: every test that names one of its symbols is selected.
        let syms = repo.csys["csys/src/machine/restorer.S"].symbols.clone().unwrap_or_default();
        assert!(syms.iter().any(|x| x == "niji_machine_restorer"), "{syms:?}");
        for t in repo.targets.iter().filter(|t| syms.iter().any(|x| t.text.contains(x.as_str()))) {
            assert!(s.tests.contains_key(&(t.krate.clone(), t.name.clone())), "{}::{} names a restorer.S symbol", t.krate, t.name);
        }
        // A trait method that uses a symbol escalates (cpuid.S: `Machine::cpuid` in sys.rs).
        let (_, s) = sel(&["csys/src/machine/cpuid.S"]);
        assert!(s.full.iter().any(|r| r.contains("trait method")), "{s:?}");
        // XTASK-PRECHECK-SKIP-ASM-AFFECTED: in the direct tier each rule maps its file (`select` above keeps the wide
        // rules, which still escalate).
        let d = |f: &str| select_tier(repo, &[f.to_string()], Tier::Direct);
        // A trait method's module as if it changed (sys.rs).
        let c = d("csys/src/machine/cpuid.S");
        assert!(c.no_escalation() && c.notes.iter().any(|n| n.contains("trait method") && n.contains("sys.rs")), "{:?} {:?}", c.train, c.notes);
        // An unlisted export: the targets naming it and those of its spec section.
        let sj = d("csys/src/machine/setjmp.S");
        assert!(sj.no_escalation() && sj.tests.values().any(|r| r.contains("names exported `")) && sj.tests.values().any(|r| r.contains("(spec/symbols.tsv)")), "{:?}", sj.train);
        // points.S's `niji_machine_aio_used` is declared, not used, by `extern unsigned char ...;` in niji_csys.h.
        let p = d("csys/src/machine/points.S");
        assert!(p.no_escalation(), "{:?}", p.train);
        // A symbol an xtask step names: that command, with the products.
        let b = d("csys/src/machine/barrier.S");
        assert!(b.no_escalation() && b.xtask_cmds.contains("native") && b.example_steps, "{:?}", b.train);
        // Linked into ld.so and used by no source, or used only by the loader: the loader targets.
        for f in ["csys/src/machine/ld_names.S", "csys/src/machine/tool.S"] {
            let l = d(f);
            assert!(l.no_escalation() && l.tests.keys().any(|(k, n)| k == "niji-ld" && n == "dlopen"), "{f}: {:?}", l.train);
        }
        // Unreadable: FULL stays (the train's), plus the targets naming its `niji_` names.
        let tl = d("csys/src/machine/tlsdesc.S");
        assert!(!tl.no_escalation() && tl.tests.values().any(|r| r.contains("tlsdesc.S: the test names")), "{:?}", tl.tests);
        // A start object: the targets naming it, no conformance program (they link niji-crt1.o alone); the owner
        // shims (libc.so.6): every conformance program too; the wide rules still escalate.
        let g = d("csys/start/gcrt1.S");
        assert!(g.no_escalation() && g.conf.is_empty() && g.tests.values().any(|r| r.contains("names `gcrt1`")), "{:?}", g.train);
        let c = d("csys/start/crti.S");
        assert!(c.no_escalation() && c.conf.is_empty() && c.tests.keys().any(|(k, n)| k == "niji" && n == "crt_products"), "{:?}", c.tests);
        let o = d("csys/owner/owner.S");
        assert!(o.no_escalation() && o.conf.len() == repo.conf.len(), "{:?}", o.train);
        assert!(!sel(&["csys/start/gcrt1.S"]).1.no_escalation(), "the wide rules still escalate a start object");
    }

    #[test]
    fn function_spans_and_traits() {
        let src = "pub fn a() {\n    ffi::niji_x();\n}\n\nfn b(\n    v: u8,\n) -> u8 {\n    a();\n    v\n}\n\nfn c() {}\n\nimpl Machine for Sys {\n    fn m(&self) {\n        b(1);\n    }\n}\n";
        let w = ["niji_x".to_string()];
        assert_eq!(affected_fns(src, &w), Some(BTreeSet::from(["a".to_string(), "b".to_string(), "m".to_string()])));
        assert!(in_trait(src, "m") && !in_trait(src, "a") && !in_trait(src, "b"));
        // Outside every function, or a C entry point: unsure.
        assert_eq!(affected_fns("static P: fn() = niji_x;\n", &w), None);
        assert_eq!(affected_fns("#[unsafe(no_mangle)]\npub extern \"C\" fn e() {\n    niji_x();\n}\n", &w), None);
        assert_eq!(affected_fns("fn e() {\n    niji_x();\n}\nexport!(e);\n", &w), None);
    }

    #[test]
    fn csys_falls_back_to_full_when_unsure() {
        for f in [
            "csys/src/machine/setjmp.S",   // defines setjmp (exported C ABI)
            "csys/src/machine/scan.S",       // defines memchr (exported C ABI, MEMCHR-2)
            "csys/src/machine/entry.S",    // defines _start
            "csys/src/machine/new_file.S", // not in the tree
            "csys/src/sys/lock.c",         // generated
            "csys/src/adapter/va.c",       // C: not read statically
            "csys/include/niji_csys.h",  // a header (no .changed.hdr diff in the unit tests' repo: not mappable)
            "csys/syscalls.tsv",           // a generator input
        ] {
            let (_, s) = sel(&[f]);
            assert!(!s.no_escalation(), "{f} must escalate to full: {s:?}");
        }
        // TOOLS-21: in the DIRECT tier a listed machine export selects its fixed machine tests, not FULL; an unlisted
        // export (setjmp, getcontext, _start) stays FULL; --tier full is FULL. CSYS-MAP-2: read against a fixture whose
        // listed files export exactly `FIXTURE_EXPORTS`, not the live exports, so a branch that adds an export cannot
        // break this test; `machine_exports_check` (`cargo xtask static`) holds the live tree to the map.
        let fx = machine_fixture(&[]);
        let t = |f: &str, tr: Tier| select_tier(&fx, &[f.to_string()], tr);
        // GATE-MATH-SHARD: a direct-tier selection of scan.S or fold.S takes about 20 s in the
        // debug build (it follows every user of their symbols), and this test asked for the same
        // two selections six times (390 s on a loaded CI host). Each is computed once, the two
        // side by side; every check below reads the same selections as before.
        let (scan, fold) = std::thread::scope(|sc| {
            let scan = sc.spawn(|| t("csys/src/machine/scan.S", Tier::Direct));
            let fold = t("csys/src/machine/fold.S", Tier::Direct);
            (scan.join().expect("scan.S selection"), fold)
        });
        let direct = |f: &str| if f.ends_with("scan.S") { &scan } else { &fold };
        for f in ["csys/src/machine/scan.S", "csys/src/machine/fold.S"] {
            let d = direct(f);
            assert!(d.no_escalation(), "{f}: a listed export must not escalate in the direct tier: {:?}", d.full);
            assert!(has_test(d, "machine_scanners") && has_test(d, "s04_strings_symbols"), "{f}: {:?}", d.tests);
            assert!(!t(f, Tier::Full).no_escalation(), "{f}: --tier full stays FULL");
        }
        assert!(has_test(&fold, "small_copy"));
        // CSYS-MAP-4: the scanner race tests run when the scanners they call (memchr, strcmp in scan.S; memcmp in fold.S) change.
        for f in ["csys/src/machine/scan.S", "csys/src/machine/fold.S"] {
            assert!(has_test(direct(f), "scanner_races"), "{f}: scanner_races must be selected in the direct tier");
        }
        // fold.S defines `niji_machine_chr_limit`, read by scan.S: the sibling is mapped as if it changed (direct tier).
        let d = &fold;
        assert!(d.notes.iter().any(|n| n.contains("mapped as if it changed") && n.contains("scan.S")), "{:?}", d.notes);
        // XTASK-PRECHECK-SKIP-ASM-AFFECTED: setjmp.S's unlisted exports now map through their namers and spec section.
        for f in ["csys/src/machine/context.S", "csys/src/machine/entry.S"] {
            assert!(!t(f, Tier::Direct).no_escalation(), "{f}: an unreadable file must stay FULL in the direct tier");
        }
        // The fixture is consistent with the map (each listed export mapped to existing targets that name it).
        assert_eq!(machine_exports_problems(&fx), None);
        // An export the map lacks: the direct tier escalates (safe), and the static check names the symbol and the fix.
        let fx = machine_fixture(&["zz_unlisted_export"]);
        assert!(!select_tier(&fx, &["csys/src/machine/scan.S".to_string()], Tier::Direct).no_escalation());
        let p = machine_exports_problems(&fx).unwrap_or_default();
        assert!(p.len() == 1 && p[0].contains("`zz_unlisted_export`") && p[0].contains("add (\"scan.S\", \"zz_unlisted_export\""), "{p:?}");
    }

    #[test]
    fn layout_manifest_names_select_the_layout_check() {
        // Trace: no spec clause (test-harness tooling; LAYOUT-MANIFEST-2, D-X.48).
        // The layout manifest and its checker name scan.S symbols (`libc.a:niji_machine_rawmemchr_entry`): in the
        // direct tier that selects `cargo xtask layout-check` on fresh products, not FULL. Read against the CSYS-MAP-2
        // fixture with one reference from each consumer added, so a manifest edit cannot break this test.
        // The live manifest is scanned: each csys symbol it names has a reference from it.
        let live = repo();
        let manifest = read(&root().join(LAYOUT_CONSUMERS[0]));
        let syms: BTreeSet<&str> = live.csys.values().filter_map(|c| c.symbols.as_ref()).flatten().map(String::as_str).collect();
        let named: Vec<&str> = manifest.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).filter(|w| syms.contains(w)).collect();
        assert!(!named.is_empty(), "{} names no csys symbol (its section-offset rows name scan.S entries)", LAYOUT_CONSUMERS[0]);
        for w in &named {
            assert!(live.csys_refs.get(*w).is_some_and(|v| v.iter().any(|r| r.file == LAYOUT_CONSUMERS[0])), "`{w}`: no reference from {}", LAYOUT_CONSUMERS[0]);
        }
        let mut fx = machine_fixture(&[]);
        let s = fx.csys["csys/src/machine/scan.S"].symbols.as_ref().and_then(|v| v.iter().find(|s| s.starts_with("niji_")).cloned()).expect("a niji_ symbol of scan.S");
        for c in LAYOUT_CONSUMERS {
            fx.csys_refs.entry(s.clone()).or_default().push(SymRef { file: c.to_string(), decl: false });
        }
        let d = select_tier(&fx, &["csys/src/machine/scan.S".to_string()], Tier::Direct);
        assert!(d.no_escalation(), "a layout-manifest name must not escalate: {:?}", d.full);
        assert!(d.xtask_cmds.contains(LAYOUT_CHECK), "{:?}", d.xtask_cmds);
        assert!(d.notes.iter().any(|n| n.contains("layout contracts") && LAYOUT_CONSUMERS.iter().all(|c| n.contains(c))), "{:?}", d.notes);
        assert!(has_test(&d, "machine_scanners"), "the listed export's tests are still selected: {:?}", d.tests);
        // The layout check reads the products, so they are built first.
        assert!(needs_products(&fx, &Selection { xtask_cmds: BTreeSet::from([LAYOUT_CHECK.to_string()]), ..Selection::default() }));
        assert!(!needs_products(&fx, &Selection::default()));
        // Any other non-Rust file naming the symbol is still an unknown consumer: FULL.
        fx.csys_refs.entry(s).or_default().push(SymRef { file: "tools/unknown.txt".into(), decl: false });
        let u = select_tier(&fx, &["csys/src/machine/scan.S".to_string()], Tier::Direct);
        assert!(u.train.iter().any(|w| w.contains("tools/unknown.txt")), "{:?}", u.train);
    }

    /// CSYS-MAP-2 fixture: the exported (non-`niji_`) symbols of the listed machine files, fixed; scan.S gets `extra` too.
    const FIXTURE_EXPORTS: &[(&str, &[&str])] = &[
        ("fold.S", &["memmove", "memcpy", "mempcpy", "__mempcpy", "memset", "memcmp", "bcmp", "__memcmpeq"]),
        ("scan.S", &["memchr"]),
    ];

    /// The live repository with the listed machine files' exports replaced by `FIXTURE_EXPORTS` (their `niji_`
    /// symbols, which tie the files to their Rust users and to each other, stay live).
    fn machine_fixture(extra: &[&str]) -> Repo {
        let mut r = Repo { hdr_diff: None, xtask_diff: None, entry_diff: None, ..Repo::load(&root()) };
        for (file, exports) in FIXTURE_EXPORTS {
            let c = r.csys.get_mut(&format!("csys/src/machine/{file}")).expect("listed machine file");
            let mut syms: Vec<String> = c.symbols.take().expect("readable").into_iter().filter(|s| s.starts_with("niji_")).collect();
            syms.extend(exports.iter().map(|s| s.to_string()));
            if *file == "scan.S" {
                syms.extend(extra.iter().map(|s| s.to_string()));
            }
            c.symbols = Some(syms);
        }
        r
    }

    #[test]
    fn csys_symbol_reading() {
        assert_eq!(csys_symbols("a.S", "\t.globl niji_a, niji_b\n\t.weak w\nniji_c:\n.Llocal:\n\tret\n"), Some(vec!["niji_a".into(), "niji_b".into(), "niji_c".into(), "w".into()]));
        assert_eq!(csys_symbols("a.S", "#include \"x.h\"\n\t.globl niji_a\n"), None);
        assert_eq!(csys_symbols("a.S", ".macro M\n.endm\n"), Some(vec![]));
        assert_eq!(csys_symbols("a.S", ".macro M b\n.Lx\\@:\n\tjmp niji_y+\\b\n.endm\n#define SLOT 4032\nniji_z:\n"), Some(vec!["niji_z".into()]));
        assert_eq!(csys_symbols("a.S", ".macro M\n\t.globl niji_a\n.endm\n"), None);
        assert_eq!(csys_symbols("a.S", ".macro M\nniji_a:\n.endm\n"), None);
        assert_eq!(csys_symbols("a.S", "#define memset niji_a\n"), None);
        assert_eq!(csys_symbols("a.S", "#define SLOT(x) x\n"), None);
        // TOOLS-9: a one-line .symver alias maps to the alias and the exported name; a malformed one stays unmappable.
        assert_eq!(
            csys_symbols("a.S", "\t.globl niji_x_alias\nniji_x_alias:\n\tjmp niji_x@PLT\n\t.symver niji_x_alias, stime@GLIBC_2.2.5\n"),
            Some(vec!["niji_x_alias".into(), "stime".into()])
        );
        assert_eq!(csys_symbols("a.S", "\t.symver a, b@@V\n"), Some(vec!["a".into(), "b".into()]));
        assert_eq!(csys_symbols("a.S", "\t.symver a\n"), None);
        assert_eq!(csys_symbols("a.S", "\t.symver a, b\n"), None);
        assert_eq!(csys_symbols("a.c", "long niji_a(void) { return 0; }\n"), None);
        let syms = SymSet::new(std::collections::HashSet::from(["niji_a", "x"]));
        let mut out = BTreeMap::new();
        sym_refs("x.rs", "    pub(crate) safe fn niji_a(s: *const u8) -> usize;\n    /// As `niji_a`\n    let n = ffi::niji_a(p);\n", &syms, &mut out);
        let r = &out["niji_a"];
        assert_eq!(r.iter().map(|r| r.decl).collect::<Vec<_>>(), [true, false], "a declaration, a comment (skipped), a use");
        // AFFECTED-SELECTION-FOLLOWUPS: the prefilter (first byte, length) keeps every symbol and drops words that share
        // only one of the two with a symbol (`niji_b`, `y`) or neither (`a`, ``).
        assert!(syms.contains("niji_a") && syms.contains("x"));
        assert!(!syms.contains("niji_b") && !syms.contains("y") && !syms.contains("xx") && !syms.contains("niji_aa") && !syms.contains("a") && !syms.contains(""));
        let long = "n".repeat(130);
        let longs = SymSet::new(std::collections::HashSet::from([long.as_str()]));
        assert!(longs.contains(&long) && !longs.contains(&"n".repeat(140)), "a symbol of 127 bytes or more is found; another long word is hashed, not matched");
    }

    #[test]
    fn csys_crate_compiles_csys() {
        assert!(read(&root().join("crates/boundary/build.rs")).contains("csys"));
        assert!(repo().crates.iter().any(|c| c.name == CSYS_CRATE && c.dir == "crates/boundary"));
    }

    #[test]
    fn an_audit_module_selects_its_checks_not_full() {
        let (_, s) = sel(&["xtask/src/policy.rs"]);
        assert!(s.no_escalation() && s.xtask_tests && s.clippy.contains_key("xtask") && s.tests.is_empty() && s.conf.is_empty(), "{s:?}");
        let (_, s) = sel(&["xtask/src/symgap.rs"]);
        assert!(s.no_escalation() && s.xtask_cmds.contains("symgap"));
        for f in ["xtask/src/so.rs", "xtask/src/spec.rs", "xtask/src/csys.rs", "xtask/src/main.rs"] {
            assert!(!sel(&[f]).1.no_escalation(), "{f} must escalate to full");
        }
    }

    #[test]
    fn a_bin_only_package_runs_its_unit_tests_through_its_bins() {
        // no spec clause: XTASK-AFFECTED-XTASK-TESTS (D-X.41). xtask has no library target, so `--lib` fails the build;
        // a library crate keeps `--lib`. xtask is reached through `wide` of a crate it depends on (niji-ld).
        let r = repo();
        assert_eq!(unit_tests_flag(r, "xtask"), "--bins");
        assert_eq!(unit_tests_flag(r, "niji"), "--lib");
        assert_eq!(unit_tests_flag(r, "niji-ld"), "--lib");
        let mut s = Selection::default();
        s.wide(r, "niji-ld", "probe");
        assert!(s.libs.contains_key("xtask"), "xtask depends on niji-ld: {:?}", s.libs.keys());
    }

    const MODULE: &str = "fn run() {\n    work();\n}\n\n#[cfg(test)]\nmod tests {\n    use super::*;\n\n    #[test]\n    fn t() {\n        run();\n    }\n}\n";

    fn diff_of(file: &str, hunks: &str) -> String {
        format!("diff --git a/{file} b/{file}\nindex 1111111..2222222 100644\n--- a/{file}\n+++ b/{file}\n{hunks}")
    }

    #[test]
    fn a_change_inside_the_test_module_is_test_code() {
        // no spec clause: D-X.41. MODULE's test body is lines 7..=12; changed lines there (or a deletion between two of
        // them) touch test code only.
        let f = "xtask/src/x.rs";
        assert_eq!(test_module_interior(MODULE), Some((7, 12)));
        assert!(test_module_change(&diff_of(f, "@@ -10,0 +11 @@ fn t() {\n+        run();\n"), f, MODULE));
        assert!(test_module_change(&diff_of(f, "@@ -9,2 +9,2 @@\n-    #[test]\n-    fn u() {\n+    #[test]\n+    fn t() {\n"), f, MODULE));
        assert!(test_module_change(&diff_of(f, "@@ -11 +10,0 @@\n-        gone();\n"), f, MODULE));
        assert!(test_module_change(&diff_of(f, "@@ -6,0 +7 @@\n+    use std::fs;\n"), f, MODULE));
    }

    #[test]
    fn a_change_outside_the_test_module_stays_full() {
        // no spec clause: D-X.41. Executed code, the module's boundaries, a column-0 line, a new or renamed file, a
        // second section, no diff for the file, or a file without a trailing test module: not test-only.
        let f = "xtask/src/x.rs";
        let no = |d: &str, text: &str| assert!(!test_module_change(d, f, text), "{d}");
        no(&diff_of(f, "@@ -2 +2 @@\n-    work();\n+    other();\n"), MODULE);
        no(&diff_of(f, "@@ -2 +2 @@\n-    work();\n+    other();\n@@ -11 +11 @@\n-        run();\n+        run2();\n"), MODULE);
        no(&diff_of(f, "@@ -5 +5 @@\n-#[cfg(not(test))]\n+#[cfg(test)]\n"), MODULE);
        no(&diff_of(f, "@@ -13 +13 @@\n-}\n+}\n"), MODULE);
        no(&diff_of(f, "@@ -10,0 +11 @@\n+}\n"), MODULE);
        // A removed column-0 line `--- x` inside a hunk is a body line, not a header to skip.
        no(&diff_of(f, "@@ -11 +10,0 @@\n---- x\n"), MODULE);
        no(&format!("diff --git a/{f} b/{f}\nnew file mode 100644\n--- /dev/null\n+++ b/{f}\n@@ -0,0 +11 @@\n+        run();\n"), MODULE);
        no(&diff_of("xtask/src/y.rs", "@@ -10,0 +11 @@\n+        run();\n"), MODULE);
        no(&format!("{}\n{}", diff_of(f, "@@ -10,0 +11 @@\n+        run();"), diff_of(f, "@@ -2 +2 @@\n-    a();\n+    b();\n")), MODULE);
        no(&diff_of(f, "@@ -10,0 +11 @@\n+        run();\n"), &format!("{MODULE}fn after() {{}}\n"));
        no(&diff_of(f, "@@ -10,0 +11 @@\n+        run();\n"), "fn run() {}\n");
        no(&diff_of(f, ""), MODULE);
    }

    #[test]
    fn xtask_test_code_selects_the_xtask_tests_and_static_not_full() {
        // no spec clause: D-X.41. xtask/tests/ always; a source only with a diff confined to its test module (the
        // real file and its own text); without a diff, or for executed code, FULL as before. --tier full stays FULL.
        let (_, s) = sel(&["xtask/tests/affected_mode.rs"]);
        assert!(s.no_escalation() && s.xtask_tests && s.xtask_cmds.contains("static") && s.clippy.contains_key("xtask") && s.tests.is_empty() && s.conf.is_empty() && s.libs.is_empty(), "{s:?}");
        assert!(!select_tier(repo(), &["xtask/tests/affected_mode.rs".to_string()], Tier::Full).no_escalation());
        let f = "xtask/src/so.rs";
        let text = &repo().xtask_texts.iter().find(|(p, _)| p == f).expect("so.rs").1;
        let (lo, hi) = test_module_interior(text).expect("so.rs ends with its test module");
        let mut r = Repo { hdr_diff: None, xtask_diff: None, entry_diff: None, ..Repo::load(&root()) };
        assert!(!select_tier(&r, &[f.to_string()], Tier::Direct).no_escalation(), "no diff: FULL");
        r.xtask_diff = Some(diff_of(f, &format!("@@ -{lo},0 +{} @@\n+        let _ = 1;\n", lo + 1)));
        let s = select_tier(&r, &[f.to_string()], Tier::Direct);
        assert!(s.no_escalation() && s.xtask_tests && s.xtask_cmds.contains("static"), "{s:?}");
        assert!(!select_tier(&r, &[f.to_string()], Tier::Full).no_escalation(), "--tier full stays FULL");
        r.xtask_diff = Some(diff_of(f, &format!("@@ -{},0 +{} @@\n+        let _ = 1;\n", lo - 3, lo - 2)));
        assert!(!select_tier(&r, &[f.to_string()], Tier::Direct).no_escalation(), "executed code: FULL");
        assert!(hi > lo);
    }

    #[test]
    fn a_plants_change_selects_exactly_the_xtask_tests_and_clippy() {
        // no spec clause: ruling #2993, plants.rs is a leaf like the audit modules, not FULL.
        let (_, s) = sel(&["xtask/src/plants.rs"]);
        assert!(s.no_escalation(), "plants.rs must not escalate to FULL: {s:?}");
        assert!(s.xtask_tests && s.xtask_cmds.is_empty() && s.tests.is_empty() && s.conf.is_empty(), "{s:?}");
        assert!(s.clippy.len() == 1 && s.clippy.contains_key("xtask"), "only the xtask clippy: {s:?}");
    }

    #[test]
    fn audit_modules_are_leaves() {
        let audit: Vec<&str> = XTASK_AUDITS.iter().map(|(m, _)| *m).collect();
        let mut files = Vec::new();
        files_under(&root().join("xtask/src"), &["rs"], &mut files);
        for p in files {
            let rel = p.strip_prefix(root()).unwrap_or(&p).to_string_lossy().replace('\\', "/");
            if rel == "xtask/src/main.rs" || rel == "xtask/src/affected.rs" || audit.contains(&rel.as_str()) {
                continue;
            }
            let text = read(&p);
            for m in &audit {
                let stem = m.trim_start_matches("xtask/src/").trim_end_matches(".rs");
                assert!(!text.contains(&format!("{stem}::")), "{rel} uses the audit module {stem}: it is no longer a leaf, take it out of XTASK_AUDITS");
            }
        }
    }

    #[test]
    fn a_long_sweep_registration_selects_the_xtask_checks_not_full() {
        // no spec clause: XTASK-AFFECTED-LONGSWEEPS (#5145). A diff touching only the long-sweep table runs the xtask
        // unit tests (the table's own tests), its clippy and `cargo xtask static` (the long-sweeps check against the
        // tests of the workspace), and selects no product test and no FULL.
        for f in ["xtask/src/longsweeps.rs", "xtask/src/float_casts.rs"] {
            let (_, s) = sel(&[f]);
            assert!(s.no_escalation(), "{f} escalated to FULL: {:?}", s.full);
            assert!(s.xtask_tests && s.xtask_cmds.contains("static") && s.tests.is_empty() && s.conf.is_empty(), "{f}: {s:?}");
            assert!(s.clippy.len() == 1 && s.clippy.contains_key("xtask"), "{f}: only the xtask clippy: {s:?}");
        }
    }

    #[test]
    fn a_records_only_change_selects_the_xtask_checks_not_full() {
        // no spec clause: XTASK-AFFECTED-XTASK (#4684). The records tool builds no product and runs no suite: the
        // xtask unit tests, the xtask clippy and `cargo xtask static` (records, records-gen, register, ...) cover it.
        for f in ["xtask/src/records/mod.rs", "xtask/src/records/check.rs", "xtask/src/kernel_index.rs", "xtask/src/bench.rs"] {
            let (_, s) = sel(&[f]);
            assert!(s.no_escalation(), "{f} is an xtask tool module off the product path, not FULL: {:?}", s.full);
            assert!(s.xtask_tests && s.xtask_cmds.contains("static") && s.tests.is_empty() && s.conf.is_empty(), "{f}: {s:?}");
            assert!(s.clippy.len() == 1 && s.clippy.contains_key("xtask"), "{f}: only the xtask clippy: {s:?}");
        }
        // `--tier full` still means everything.
        assert!(!select_tier(repo(), &["xtask/src/records/mod.rs".to_string()], Tier::Full).no_escalation());
    }

    #[test]
    fn a_product_build_path_change_still_selects_full() {
        // no spec clause: XTASK-AFFECTED-XTASK. The product build, its image tools, the generators, the test runners and
        // the dispatcher can change any product or test outcome.
        for f in ["xtask/src/so.rs", "xtask/src/hottext.rs", "xtask/src/coldbss.rs", "xtask/src/layout.rs", "xtask/src/csys.rs", "xtask/src/csys/veneer.rs", "xtask/src/math.rs", "xtask/src/nextest.rs", "xtask/src/spec.rs", "xtask/src/trace.rs", "xtask/src/main.rs", "xtask/src/labnames.rs", "xtask/src/new_module.rs", "xtask/Cargo.toml"] {
            assert!(!sel(&[f]).1.no_escalation(), "{f} takes part in building or checking the products: FULL");
        }
    }

    #[test]
    fn a_hottext_change_selects_the_layout_tests() {
        // no spec clause: XTASK-AFFECTED-XTASK, XTASK-AFFECTED-LAYOUT. hottext.rs groups libc.a's hot text: the
        // start-up layout tests measure it (and the change stays FULL: the products change).
        let (_, s) = sel(&["xtask/src/hottext.rs"]);
        for (k, t) in LAYOUT_TESTS {
            assert!(s.tests.contains_key(&(k.to_string(), t.to_string())), "hottext.rs must select {k}/{t}: {:?}", s.tests.keys().collect::<Vec<_>>());
        }
        assert!(!s.no_escalation());
    }

    /// Does xtask source `text` name module `m` (`m::` after `crate::`, `super::` or a non-path character, or `m`
    /// inside a `crate::{...}` import)? `niji_ld::arch::` is another crate's module, not xtask's `arch`.
    fn names_xtask_module(text: &str, m: &str) -> bool {
        let pat = format!("{m}::");
        let path_use = text.match_indices(&pat).any(|(i, _)| {
            let before = &text[..i];
            before.ends_with("crate::") || before.ends_with("super::") || !before.chars().next_back().is_some_and(|c| c.is_alphanumeric() || c == '_' || c == ':')
        });
        let import = text.split("crate::{").skip(1).any(|g| g.split('}').next().unwrap_or_default().split(|c: char| !(c.is_alphanumeric() || c == '_')).any(|w| w == m));
        path_use || import
    }

    #[test]
    fn tool_modules_stay_off_the_product_path() {
        // no spec clause: XTASK-AFFECTED-XTASK. A module of XTASK_TOOLS is named only by main.rs, this command, other
        // tool or audit modules, or an XTASK_TOOL_USES row; and the full gate's steps call it only where
        // `cargo xtask static` calls it too.
        let audits: Vec<&str> = XTASK_AUDITS.iter().filter_map(|(p, _)| xtask_module(p)).collect();
        let tools: Vec<&str> = XTASK_TOOLS.iter().map(|(m, _)| *m).collect();
        let mut files = Vec::new();
        files_under(&root().join("xtask/src"), &["rs"], &mut files);
        let files: Vec<(String, String)> = files.iter().map(|p| (p.strip_prefix(root()).unwrap_or(p).to_string_lossy().replace('\\', "/"), read(p))).collect();
        for m in &tools {
            assert!(files.iter().any(|(r, _)| xtask_module(r) == Some(*m)), "XTASK_TOOLS names {m}, which has no source under xtask/src");
            for (rel, text) in &files {
                let user = xtask_module(rel).unwrap_or_default();
                if user == *m || user == "main" || user == "affected" || tools.contains(&user) || audits.contains(&user) || !names_xtask_module(text, m) {
                    continue;
                }
                assert!(XTASK_TOOL_USES.iter().any(|(u, t, _)| *u == user && t == m), "{rel} names the tool module {m}: it is on the product path now; take {m} out of XTASK_TOOLS or, if the use is a check of `cargo xtask static` or `cargo xtask precheck` only, add an XTASK_TOOL_USES row");
            }
        }
        let main = read(&root().join("xtask/src/main.rs"));
        let body = |name: &str| ["\nfn ", "\npub(crate) fn "].iter().find_map(|p| main.split(&format!("{p}{name}(")).nth(1)).and_then(|b| b.split("\n}\n").next()).unwrap_or_default().to_string();
        // The gate's steps: test_steps and the cheap steps it runs through `cheap_step`; static's checks: the list
        // `static_list` returns, which `static_checks` runs (HANDBACK-INLOOP-CHECKS split both out).
        let (steps, checks) = (body("test_steps") + &body("cheap_step"), body("static_checks") + &body("static_list"));
        assert!(steps.contains("so::run_so") && steps.contains("fuzz::check") && checks.contains("records::check"), "main.rs's test_steps / cheap_step / static_checks / static_list not found");
        for m in &tools {
            assert!(!names_xtask_module(&steps, m) || names_xtask_module(&checks, m), "the full gate's steps call the tool module {m}, which `cargo xtask static` does not: take it out of XTASK_TOOLS");
        }
        // The rows of XTASK_TOOL_USES are real uses (a stale row would hide a later one).
        for (u, t, _) in XTASK_TOOL_USES {
            assert!(files.iter().any(|(r, text)| xtask_module(r) == Some(*u) && names_xtask_module(text, t)), "XTASK_TOOL_USES: {u} no longer names {t}: remove the row");
        }
    }

    #[test]
    fn a_conformance_header_selects_its_includers() {
        let (repo, s) = sel(&["conformance/c/not_included.h"]);
        assert!(s.no_escalation() && s.conf.len() == repo.conf.len(), "a header nobody includes by name: every program");
        assert!(!sel(&["conformance/c/sub/x.h"]).1.no_escalation());
    }

    #[test]
    fn only_mode_selects_exactly_the_named_binaries() {
        let repo = repo();
        let s = select_only(repo, "s12_stdio_clauses,conformance:s12_printf,lib:niji-math").unwrap_or_else(|e| panic!("{e}"));
        assert!(s.only && s.no_escalation() && s.tests.len() == 1 && has_test(&s, "s12_stdio_clauses"));
        assert!(s.conf.len() == 1 && s.conf.contains_key("s12_printf") && s.libs.len() == 1 && s.clippy.is_empty());
        let krate = &s.tests.keys().next().map(|(c, _)| c.clone()).unwrap_or_default();
        assert!(select_only(repo, &format!("{krate}::s12_stdio_clauses")).is_ok());
        for bad in ["no_such_target", "conformance:no_such", "lib:no-such", "", "niji-kernel::s12_stdio_clauses"] {
            assert!(select_only(repo, bad).is_err(), "{bad}");
        }
    }

    fn tier(files: &[&str], t: Tier) -> Selection {
        select_tier(repo(), &files.iter().map(|s| s.to_string()).collect::<Vec<_>>(), t)
    }

    // XTASK-PLANTS-TRACKED-COPY red-before-green: legacy::intl has no section and no `posix/sNN` one-hop user (its users
    // are boundary::catalog and boundary::data); the gettext entries of posix/s07_locale name boundary::catalog. The
    // products test diffing the catalogs names no module, only §7.7/§7.8. Before: not selected for an intl.rs change.
    #[test]
    fn direct_tier_selects_the_products_tests_of_the_c_entries_a_helper_reaches() {
        let repo = repo();
        let t = repo.targets.iter().find(|t| t.name == "catalogs_products").unwrap_or_else(|| panic!("catalogs_products"));
        assert!(t.products && t.sections.contains(&7), "catalogs_products diffs the products and carries §7");
        let d = tier(&["crates/legacy/src/intl.rs"], Tier::Direct);
        assert!(d.no_escalation() && d.direct, "{:?}", d.full);
        let k = (t.krate.clone(), t.name.clone());
        assert!(d.tests.contains_key(&k), "intl.rs must select catalogs_products: {:?}", d.tests.keys().collect::<Vec<_>>());
        assert!(d.tests[&k].contains("C entry the change reaches"), "{}", d.tests[&k]);
        let w = tier(&["crates/legacy/src/intl.rs"], Tier::Wide);
        assert!(d.tests.keys().all(|k| w.tests.contains_key(k)), "direct stays inside wide");
    }

    // GATE-TIER-2 red-before-green: a conformance program is C, so no module name reaches it; it is reached through the
    // entry points it calls. s12_printf calls `printf`/`snprintf` (csys -> `niji_vfprintf4` etc., whose bodies name
    // boundary::printf, a one-hop user of core::printf). Before: 0 conformance programs for a core printf change.
    #[test]
    fn direct_tier_reaches_conformance_programs_through_their_entry_points() {
        let repo = repo();
        assert!(repo.conf.iter().any(|c| c.name == "s12_printf" && c.calls.contains("printf")), "s12_printf calls printf");
        let d = tier(&["crates/core/src/printf.rs"], Tier::Direct);
        assert!(d.no_escalation() && d.conf.contains_key("s12_printf"), "{:?}", d.conf.keys().collect::<Vec<_>>());
        assert!(d.conf["s12_printf"].contains("calls `"), "{}", d.conf["s12_printf"]);
        // Only programs calling an entry that reaches the change: one calling no stdio entry is not selected.
        let w = tier(&["crates/core/src/printf.rs"], Tier::Wide);
        assert!(d.conf.keys().all(|c| repo.conf.iter().any(|x| x.name == *c && !x.calls.is_empty())), "every selected program calls an entry");
        assert!(d.conf.len() < repo.conf.len(), "direct {} of {} programs (wide {})", d.conf.len(), repo.conf.len(), w.conf.len());
        // A program reached through an entry shares the entry module's section: s00_errno's `fclose` does not pull it in.
        let s = tier(&["crates/boundary/src/stdio.rs"], Tier::Direct);
        for (c, why) in s.conf.iter().filter(|(_, w)| w.contains("calls `")) {
            let secs = &repo.conf.iter().find(|x| x.name == *c).unwrap_or_else(|| panic!("{c}")).sections;
            assert!(secs.contains(&12), "{c} selected through an entry of another section: {why}");
        }
    }

    // GATE-TIER-2 red-before-green: a module re-exported at its crate root resolves to the modules naming the
    // re-exported items (`niji_kernel::Errno`), so it stays direct. Before: wide (every dependent crate).
    #[test]
    fn direct_tier_resolves_re_exports_to_their_users() {
        let repo = repo();
        let kernel = repo.crates.iter().find(|c| c.dir == "crates/kernel").map(|c| c.name.clone()).unwrap_or_default();
        let root = repo.nodes.iter().find(|n| n.root && n.krate == kernel).unwrap_or_else(|| panic!("kernel root"));
        assert!(root.reexports.iter().any(|st| st.contains("errno") && st.contains("Errno") && !st.contains("*")), "kernel re-exports errno::Errno");
        let d = tier(&["crates/kernel/src/errno.rs"], Tier::Direct);
        assert!(d.no_escalation() && d.wide_crates.is_empty(), "stays direct: wide {:?}", d.wide_crates);
        // Library modules import `niji_kernel::errno::Errno`; test targets name the re-export (`niji_kernel::Errno`).
        let via_item: Vec<&Target> = repo.targets.iter().filter(|t| t.krate != kernel && t.refs.contains(&(Some(kernel.clone()), "Errno".to_string()))).collect();
        assert!(!via_item.is_empty(), "some test target names the re-exported `Errno`");
        for t in via_item {
            assert!(d.tests.contains_key(&(t.krate.clone(), t.name.clone())), "{}::{} names {kernel}::Errno but is not selected", t.krate, t.name);
        }
        assert!(d.tests.len() < tier(&["crates/kernel/src/errno.rs"], Tier::Wide).tests.len());
    }

    // GATE-TIER: the direct tier keeps every target that names the changed module, and is narrower than wide.
    #[test]
    fn direct_tier_keeps_the_namers_and_is_narrower_than_wide() {
        let repo = repo();
        for (f, m) in [("crates/core/src/printf.rs", "printf"), ("crates/core/src/locale/mod.rs", "locale")] {
            let (d, w) = (tier(&[f], Tier::Direct), tier(&[f], Tier::Wide));
            assert!(d.no_escalation() && d.direct, "{f}: {:?}", d.full);
            for k in reachers(repo, m) {
                assert!(d.tests.contains_key(&k), "{f}: {k:?} names {m}:: but is not in the direct tier");
            }
            assert!(d.tests.keys().all(|k| w.tests.contains_key(k)), "{f}: direct must be inside wide");
            assert!(d.tests.len() < w.tests.len(), "{f}: direct {} vs wide {} targets", d.tests.len(), w.tests.len());
            assert!(d.libs.contains_key("niji"), "{f}: the owning crate's unit tests");
        }
        let d = tier(&["crates/core/src/printf.rs"], Tier::Direct);
        assert!(has_test(&d, "printf_products") && !has_test(&d, "s18_processes_clauses"), "{:?}", d.tests.keys());
    }

    // GATE-TIER red-before-green: the one-hop users are followed. Some target names a one-hop user of
    // core::printf (not the module itself) and is selected only through it; dropping the users fails here.
    #[test]
    fn direct_tier_follows_one_hop_users() {
        let repo = repo();
        let d = tier(&["crates/core/src/printf.rs"], Tier::Direct);
        let users: Vec<&Node> = repo.nodes.iter().filter(|n| d.modules.contains(&(n.krate.clone(), n.name.clone())) && !(n.krate == "niji" && n.name == "printf")).collect();
        assert!(!users.is_empty(), "core::printf has one-hop users");
        // Some change in core selects a target through the name of a one-hop user (not the changed module).
        let mut via_user = Vec::new();
        for n in repo.nodes.iter().filter(|n| n.krate == "niji" && !n.root) {
            let f = format!("crates/core/src/{}.rs", n.name);
            let s = tier(&[f.as_str()], Tier::Direct);
            via_user.extend(s.tests.iter().filter(|(_, why)| why.contains("names `") && !why.contains(&format!("names `{}`", n.name))).map(|(k, _)| (n.name.clone(), k.clone())));
        }
        assert!(!via_user.is_empty(), "no target is ever selected through a one-hop user");
        // Not transitive: a user of a user is not a module of the selection unless it names printf itself.
        let w = tier(&["crates/core/src/printf.rs"], Tier::Wide);
        assert!(d.modules.len() < w.modules.len(), "direct {} vs wide {} modules", d.modules.len(), w.modules.len());
    }

    // GATE-TIER: the tier does not touch the escalations (GATE-DEV-NO-FULL: the direct tier hands them to the train),
    // and `full` is everything.
    #[test]
    fn direct_tier_keeps_the_full_escalations_and_root_files_stay_wide() {
        for f in ["csys/src/x.c", "crates/abi/src/lib.rs", "Cargo.toml", "crates/boundary/build.rs", "xtask/src/main.rs", "spec/clauses.tsv", "include/niji/native.h", "crates/libc-so/src/lib.rs"] {
            assert!(!tier(&[f], Tier::Direct).no_escalation(), "{f} must still escalate (to the train) in the direct tier");
        }
        assert!(!tier(&["docs/x.md"], Tier::Full).no_escalation(), "--tier full escalates");
        let (repo, d) = (repo(), tier(&["crates/core/src/lib.rs"], Tier::Direct));
        assert_eq!(d.conf.len(), repo.conf.len(), "a crate root is still wide");
        let d = tier(&["crates/products/tests/text/printf_products.rs"], Tier::Direct);
        assert!(d.tests.len() == 1 && has_test(&d, "printf_products"), "a test file selects its target");
    }

    // PRODUCTS-AREA-BINARIES (D-X.218): the modules of an area binary are selected one by one, as their targets were.
    #[test]
    fn an_area_module_selects_its_own_test_set_only() {
        // no spec clause: test tooling (PRODUCTS-AREA-BINARIES), not libc behaviour.
        let pkg = crate::products_area::PACKAGE;
        for t in [Tier::Direct, Tier::Wide] {
            let d = tier(&["crates/products/tests/text/getopt_products.rs"], t);
            let tests: Vec<_> = d.tests.keys().cloned().collect();
            assert_eq!(tests, [(pkg.to_string(), "getopt_products".to_string())], "{t:?}: one module, not its area");
        }
    }

    #[test]
    fn an_area_root_selects_every_module_of_its_area() {
        // no spec clause: test tooling (PRODUCTS-AREA-BINARIES).
        let d = tier(&["crates/products/tests/text/main.rs"], Tier::Direct);
        let mut got: Vec<&str> = d.tests.keys().map(|(_, t)| t.as_str()).collect();
        got.sort_unstable();
        let mut want = crate::products_area::modules_of("text").to_vec();
        want.sort_unstable();
        assert_eq!(got, want);
        assert!(d.tests.keys().all(|(c, _)| c == crate::products_area::PACKAGE), "{:?}", d.tests.keys());
        // By the area rule, not by the fallback for an unknown file (the whole package, which one area cannot tell apart).
        assert!(d.tests.values().all(|why| why.contains("the area binary's root declares the module")), "{:?}", d.tests);
    }

    #[test]
    fn an_oracle_program_selects_the_area_module_that_runs_it_by_path() {
        // no spec clause: test tooling (PRODUCTS-AREA-BINARIES).
        let d = tier(&["crates/core/tests/oracle/getopt_diff.c"], Tier::Direct);
        let pkg: Vec<&str> = d.tests.keys().filter(|(c, _)| c == crate::products_area::PACKAGE).map(|(_, t)| t.as_str()).collect();
        assert_eq!(pkg, ["getopt_products"], "{:?}", d.tests.keys());
        let d = tier(&["crates/core/tests/support/oracle.rs"], Tier::Direct);
        assert!(crate::products_area::modules_of("text").iter().filter(|m| !m.contains("corpus")).all(|m| has_test(&d, m)), "every module including the helper: {:?}", d.tests.keys());
    }

    #[test]
    fn a_step_over_area_modules_keeps_only_them() {
        // no spec clause: test tooling (PRODUCTS-AREA-BINARIES).
        let keep = ["getopt_products".to_string()];
        assert_eq!(with_modules(Vec::new(), true, Some(&keep)), ["-E", "test(/^getopt_products::/)"]);
        assert_eq!(with_modules(vec!["-E".into(), "not (x)".into()], true, Some(&keep)), ["-E", "(not (x)) & (test(/^getopt_products::/))"]);
        assert_eq!(with_modules(Vec::new(), false, Some(&keep)), ["--", "getopt_products::"]);
        assert_eq!(with_modules(vec!["-E".into(), "y".into()], true, None), ["-E", "y"]);
        let id = "niji-products::text getopt_products::getopt_equals_the_reference";
        assert!(matches!(FailedId::parse(id), FailedId::Target(c, t) if c == crate::products_area::PACKAGE && t == "getopt_products"));
    }

    // GATE-DEV-NO-FULL: in the per-fix tiers an escalated file of every class selects its bounded set, prints the
    // train's line where the FULL line was, runs every cheap FULL step and `static`, and never runs FULL.
    #[test]
    fn per_fix_tiers_leave_full_to_the_train_with_a_bounded_set_per_class() {
        // Trace: no spec clause (test-harness tooling; GATE-DEV-NO-FULL).
        let repo = repo();
        let cases = [
            ("xtask/src/main.rs", TrainClass::Xtask),
            ("xtask/src/so.rs", TrainClass::Xtask),
            ("xtask/src/headers.rs", TrainClass::Xtask),
            ("xtask/src/native_examples.rs", TrainClass::Xtask),
            ("csys/src/x.c", TrainClass::Image),
            ("crates/abi/src/lib.rs", TrainClass::Image),
            ("crates/libc-so/src/lib.rs", TrainClass::Image),
            ("spec/clauses.tsv", TrainClass::Generated),
            ("include/niji/native.h", TrainClass::Generated),
            ("Cargo.toml", TrainClass::Config),
            ("crates/boundary/build.rs", TrainClass::Config),
            ("nowhere/x.txt", TrainClass::Unknown),
        ];
        for (f, class) in cases {
            assert_eq!(TrainClass::of(f), class, "{f}");
            for t in [Tier::Direct, Tier::Wide] {
                let s = tier(&[f], t);
                assert!(s.full.is_empty(), "{f} ({t:?}) must not run FULL: {:?}", s.full);
                assert!(!s.train.is_empty() && s.train.iter().all(|r| r.starts_with(&format!("{f}: "))), "{f} ({t:?}): {:?}", s.train);
                let lines = train_lines(&s);
                assert!(lines.iter().all(|l| l.starts_with(&format!("FULL: the train's ({f}: ")) && l.ends_with(')')), "{lines:?}");
                assert_eq!(prechecks(&s), crate::precheck::CHEAP_STEPS, "{f} ({t:?}): every cheap FULL step first");
                assert!(s.xtask_cmds.contains("static") && s.notes.iter().any(|n| n.starts_with(&format!("{f}: {class:?} bounded set"))), "{f}: {s:?}");
                // Bounded: never every conformance program through the class's own set (a crate root may go wide).
                if !f.ends_with("lib.rs") {
                    assert!(s.conf.len() < repo.conf.len(), "{f} ({t:?}): every conformance program is not bounded");
                }
            }
            // `--tier full` (CI's landing gate) and the bench-rows view keep the escalation FULL.
            let full = tier(&[f], Tier::Full);
            assert!(!full.full.is_empty() && full.train.is_empty(), "{f}: --tier full is unchanged");
            assert!(!select_opts(repo, &[f.to_string()], true).full.is_empty(), "{f}: bench-rows still sees FULL");
        }
        let has_lib = |s: &Selection, c: &str| s.libs.contains_key(c);
        let layout = |s: &Selection| LAYOUT_TESTS.iter().all(|(k, t)| has_test(s, t) && repo.targets.iter().any(|x| x.krate == *k && x.name == *t));
        // xtask code: its unit tests and clippy; an image tool its command and the start-up layout tests on products;
        // a generator its check; an example driver its example step on products.
        let s = tier(&["xtask/src/main.rs"], Tier::Direct);
        assert!(s.xtask_tests && s.clippy.contains_key("xtask") && s.tests.is_empty() && s.libs.is_empty(), "{s:?}");
        let s = tier(&["xtask/src/so.rs"], Tier::Direct);
        assert!(s.xtask_cmds.contains(LAYOUT_CHECK) && layout(&s) && needs_products(repo, &s), "{s:?}");
        assert!(tier(&["xtask/src/headers.rs"], Tier::Direct).gen_prechecks.contains("headers-gen-check"));
        let s = tier(&["xtask/src/native_examples.rs"], Tier::Direct);
        assert!(s.xtask_cmds.contains("native") && s.example_steps && needs_products(repo, &s), "{s:?}");
        // The image's bottom layers: products with the layout tests, k5, the owner and its one-hop dependents.
        for (f, owner) in [("csys/src/x.c", CSYS_CRATE.to_string()), ("crates/abi/src/lib.rs", repo.crate_of("crates/abi/src/lib.rs").unwrap().name.clone())] {
            let s = tier(&[f], Tier::Direct);
            let hop: Vec<&Crate> = repo.crates.iter().filter(|c| c.deps.contains(&owner)).collect();
            assert!(!hop.is_empty(), "{owner} has dependents");
            assert!(s.k5 && layout(&s) && needs_products(repo, &s) && has_lib(&s, &owner) && s.clippy.contains_key(&owner) && hop.iter().all(|c| has_lib(&s, &c.name)), "{f}: {s:?}");
        }
        // A generated table: the code that reads it, nothing wide.
        let s = tier(&["spec/clauses.tsv"], Tier::Direct);
        let readers: Vec<&Target> = repo.targets.iter().filter(|t| names_path(&t.text, "spec/clauses.tsv")).collect();
        assert!(readers.iter().all(|t| s.tests.contains_key(&(t.krate.clone(), t.name.clone()))) && s.wide_crates.is_empty(), "{s:?}");
        // Build configuration: clippy; a crate's own manifest or build script its tests.
        assert!(tier(&["Cargo.toml"], Tier::Direct).clippy.contains_key("workspace"));
        let s = tier(&["crates/boundary/build.rs"], Tier::Direct);
        assert!(has_lib(&s, "niji-boundary") && repo.targets.iter().filter(|t| t.krate == "niji-boundary").all(|t| s.tests.contains_key(&(t.krate.clone(), t.name.clone()))), "{s:?}");
    }

    // GATE-TIER-3: an rt-internal module reaches its own crate's test targets (REALLOC-GROW-2: a heap.rs plant must run
    // niji-rt::heap_and_sync). Every niji-rt target naming an rt module is selected for a change to it.
    #[test]
    fn direct_tier_selects_the_own_crate_targets_of_an_internal_module() {
        let repo = repo();
        let d = tier(&["crates/rt/src/heap.rs"], Tier::Direct);
        assert!(d.tests.contains_key(&("niji-rt".to_string(), "heap_and_sync".to_string())), "{:?}", d.tests.keys().collect::<Vec<_>>());
        assert!(d.libs.contains_key("niji-rt"));
        for n in repo.nodes.iter().filter(|n| n.krate == "niji-rt" && !n.root) {
            let s = tier(&[format!("crates/rt/src/{}.rs", n.name).as_str()], Tier::Direct);
            for t in repo.targets.iter().filter(|t| t.krate == "niji-rt" && t.refs.contains(&(Some("niji-rt".to_string()), n.name.clone()))) {
                assert!(s.tests.contains_key(&(t.krate.clone(), t.name.clone())), "{} not selected for rt::{}", t.name, n.name);
            }
        }
    }

    // GATE-TIER-3 red-before-green: one file of `tests/oracle/` selects the targets whose own source names it (or names
    // the run script that names it), not every target naming the directory (AIO-510: 48 targets for aio_diff.c).
    #[test]
    fn direct_tier_maps_a_support_file_to_the_targets_naming_it() {
        let repo = repo();
        let all = repo.targets.iter().filter(|t| t.krate == "niji" && t.support.contains("oracle")).count();
        let d = tier(&["crates/core/tests/oracle/aio_diff.c"], Tier::Direct);
        assert!(d.tests.contains_key(&("niji".to_string(), "aio_products".to_string())), "{:?}", d.tests.keys().collect::<Vec<_>>());
        assert!(d.tests.len() < all, "{} of {all} oracle targets", d.tests.len());
        for (t, why) in &d.tests {
            let tt = repo.targets.iter().find(|x| x.krate == t.0 && x.name == t.1).unwrap_or_else(|| panic!("{t:?}"));
            assert!(tt.text[..tt.own].contains("aio_"), "{t:?} selected without naming the file: {why}");
        }
        // A Rust file of a support directory is not mapped by name (it is reached through `mod`): `support_users`.
        let names = |f: &str| support_namers(repo, "crates/core", "niji", &f.split('/').skip(3).collect::<Vec<_>>(), f);
        assert!(names("crates/core/tests/oracle/x.rs").is_none());
        assert!(names("crates/core/tests/oracle/no_such_file_named.c").is_none(), "an unnamed file keeps the directory rule");
    }

    // AFFECTED-SELECTION-FOLLOWUPS red-before-green (no spec clause): a Rust file of a support directory selects the
    // targets that compile it (`Target::uses`, followed through `#[path]`, `mod` and `include!`), not every target whose
    // text names the directory. Before: `support/timeout.rs` selected all 157 core targets (45 compile it, by their
    // dep-info) and `helpers/exec_stage.rs` 10 (3 compile it).
    #[test]
    fn direct_tier_maps_a_support_rust_file_to_the_targets_compiling_it() {
        let repo = repo();
        let core = |dir: &str| repo.targets.iter().filter(|t| t.krate == "niji" && t.support.contains(dir)).collect::<Vec<_>>();
        let own_includes = |t: &Target, f: &str| t.text[..t.own].lines().any(|l| l.trim().starts_with("#[path") && l.contains(f));
        for (f, dir) in [("crates/core/tests/support/timeout.rs", "support"), ("crates/core/tests/helpers/exec_stage.rs", "helpers"), ("crates/core/tests/support/contain.rs", "support")] {
            let d = tier(&[f], Tier::Direct);
            let file = f.rsplit('/').next().unwrap_or(f);
            for t in core(dir) {
                let sel = d.tests.contains_key(&("niji".to_string(), t.name.clone()));
                let uses = t.uses.as_ref().is_none_or(|u| u.contains(f));
                assert_eq!(sel, uses, "{f}: niji::{} selected {sel}, compiles it {uses} ({:?})", t.name, t.uses);
                // Its text (references, sections, products) holds only the support files it compiles.
                assert_eq!(t.text.contains(repo.support_texts[f].as_str()), uses, "{f}: niji::{} text holds the file: {}", t.name, !uses);
                if own_includes(t, &format!("{dir}/{file}")) {
                    assert!(sel, "{f}: niji::{} includes it with #[path] and is not selected", t.name);
                }
            }
            let own = d.tests.keys().filter(|(k, _)| k == "niji").count();
            assert!(own * 2 < core(dir).len(), "{f}: {own} of {} targets naming `{dir}`", core(dir).len());
        }
        // A test of another crate including a support file by path: niji-math's tests and core's `verdict.rs`.
        let v = tier(&["crates/core/tests/support/verdict.rs"], Tier::Direct);
        let users: Vec<&Target> = repo.targets.iter().filter(|t| t.krate == "niji-math" && t.text[..t.own].contains("core/tests/support/verdict.rs")).collect();
        assert!(!users.is_empty() && users.iter().all(|t| v.tests.contains_key(&(t.krate.clone(), t.name.clone()))), "{:?}", v.tests.keys().filter(|(k, _)| k != "niji").collect::<Vec<_>>());
        // Followed through a support file: `support/oracle.rs` includes `contain.rs`.
        for t in core("support").into_iter().filter(|t| own_includes(t, "support/oracle.rs")) {
            assert!(t.uses.as_ref().is_some_and(|u| u.contains("crates/core/tests/support/contain.rs")), "niji::{}: {:?}", t.name, t.uses);
        }
        let c = ["t/sup/a.rs", "t/sup/b.rs", "t/common/mod.rs", "t/x/b.rs"];
        assert_eq!(support_edges("#[path = \"sup/a.rs\"]\nmod a;\n// see sup/b.rs\nmod common;\n", &c), Some(vec!["t/common/mod.rs", "t/sup/a.rs"]), "a #[path] by file name, a `mod` by module name, no comment");
        assert_eq!(support_edges("let s = include_str!(\"b.rs\");\npub mod q;\n", &c), Some(vec!["t/sup/b.rs", "t/x/b.rs"]), "every file of that name");
        assert_eq!(support_edges("include!(concat!(env!(\"D\"), x));\n", &c), Some(vec![]), "a literal in the line: read as names");
        assert_eq!(support_edges("include!(path!());\n", &c), None, "an include without a literal: cannot be told");
        assert_eq!(support_edges("mod sup;\n", &c), None, "a directory module without mod.rs: cannot be told");
    }

    // SELECT-CORE-SUPPORT-HELPER red-before-green (no spec clause): a Rust file of a support directory that no target of
    // its crate compiles selects none of them (only those whose includes cannot be followed); another crate's tests that
    // include it by path still run. Before: `support/verdict.rs` and `support/verdict_programs.rs` (no core target
    // compiles either; niji-math's tests include `verdict.rs`) selected all 154 core targets. A target that starts
    // compiling the file is selected the day it does; a file not in the tree (deleted, renamed) keeps the directory rule.
    #[test]
    fn direct_tier_selects_no_core_target_for_a_support_file_none_compiles() {
        let repo = repo();
        let naming = |r: &Repo| r.targets.iter().filter(|t| t.krate == "niji" && t.support.contains("support")).map(|t| t.name.clone()).collect::<BTreeSet<_>>();
        let core = |s: &Selection| s.tests.keys().filter(|(k, _)| k == "niji").map(|(_, n)| n.clone()).collect::<BTreeSet<_>>();
        for f in ["crates/core/tests/support/verdict.rs", "crates/core/tests/support/verdict_programs.rs"] {
            assert!(repo.support_rust.contains(f), "{f}: a support file in the tree");
            let untold: BTreeSet<String> = repo.targets.iter().filter(|t| t.krate == "niji" && t.support.contains("support") && t.uses.as_ref().is_none_or(|u| u.contains(f))).map(|t| t.name.clone()).collect();
            let d = tier(&[f], Tier::Direct);
            assert_eq!(core(&d), untold, "{f}: the core targets selected are those that compile it or cannot be told");
            assert!(untold.len() * 10 < naming(repo).len(), "{f}: {} of {} core targets", untold.len(), naming(repo).len());
        }
        let v = tier(&["crates/core/tests/support/verdict.rs"], Tier::Direct);
        assert!(v.tests.keys().any(|(k, _)| k == "niji-math"), "niji-math's tests including verdict.rs by path: {:?}", v.tests.keys().collect::<Vec<_>>());
        // A new test that starts using the helper: its `uses`, read by `support_edges` from its source, holds the file.
        let f = "crates/core/tests/support/verdict.rs";
        let mut r = Repo { hdr_diff: None, xtask_diff: None, entry_diff: None, ..Repo::load(&root()) };
        let cands: Vec<&str> = r.support_rust.iter().filter(|p| p.starts_with("crates/core/tests/support/")).map(String::as_str).collect();
        let uses = support_edges("#[path = \"support/verdict.rs\"]\nmod verdict;\n", &cands).map(|u| u.into_iter().map(String::from).collect::<BTreeSet<_>>());
        assert_eq!(uses.as_ref().map(|u| u.iter().map(String::as_str).collect::<Vec<_>>()), Some(vec![f]));
        r.targets.push(Target { krate: "niji".into(), name: "new_verdict_user".into(), sections: BTreeSet::new(), refs: BTreeSet::new(), support: BTreeSet::from(["support".to_string()]), products: false, text: String::new(), own: 0, uses });
        let s = select_tier(&r, &[f.to_string()], Tier::Direct);
        assert!(core(&s).contains("new_verdict_user"), "a new user of {f} is selected: {:?}", core(&s));
        assert!(core(&s).len() * 10 < naming(&r).len(), "and only the users: {} of {}", core(&s).len(), naming(&r).len());
        // Not in the tree (deleted or renamed), so a target may still include it by its old path: every target naming
        // the directory.
        r.targets.pop();
        r.support_rust.remove(f);
        assert_eq!(core(&select_tier(&r, &[f.to_string()], Tier::Direct)), naming(&r), "{f} deleted: the directory rule");
    }

    // GATE-TIER-3 red-before-green: a sectionless core module does not pull in other sections' programs through
    // sectionless cross-crate helpers (pattern -> boundary::process -> `_exit` -> s01_abort); printf still reaches s12.
    #[test]
    fn direct_tier_follows_cross_crate_users_only_into_matching_sections() {
        let d = tier(&["crates/core/src/pattern/mod.rs"], Tier::Direct);
        for p in ["s01_abort", "s01_argp", "s01_cxa_finalize"] {
            assert!(!d.conf.contains_key(p), "{p}: {}", d.conf[p]);
        }
        let p = tier(&["crates/core/src/printf.rs"], Tier::Direct);
        assert!(p.conf.contains_key("s12_printf"), "{:?}", p.conf.keys().collect::<Vec<_>>());
    }

    // XTASK-AFFECTED-EXAMPLES red-before-green (no spec clause): a crate example that a step of `cargo xtask test`
    // builds and runs selects that step's command on fresh products. Before: the native examples escalated to FULL
    // and the boundary's `secure_zero_codegen` (built by the native-examples step) selected its crate's clippy only.
    #[test]
    fn direct_tier_maps_an_example_to_the_step_that_runs_it() {
        for (f, want) in [
            ("crates/native/examples/demo/mod.rs", &["native", "rust-dylib"][..]),
            ("crates/native/examples/native_static.rs", &["native"]),
            ("crates/native/examples/native_dynamic.rs", &["native"]),
            ("crates/native/examples/native_rust_dylib.rs", &["rust-dylib"]),
            ("crates/boundary/examples/secure_zero_codegen.rs", &["native"]),
        ] {
            for t in [Tier::Direct, Tier::Wide] {
                let s = tier(&[f], t);
                let got: BTreeSet<&str> = s.xtask_cmds.iter().map(String::as_str).filter(|c| ["native", "rust-dylib"].contains(c)).collect();
                assert!(s.no_escalation(), "{f} ({t:?}): {:?}", s.full);
                assert_eq!(got, want.iter().copied().collect::<BTreeSet<_>>(), "{f} ({t:?}): {:?}", s.xtask_cmds);
                assert!(needs_products(repo(), &s), "{f} ({t:?}): the example steps link against the products");
            }
        }
    }

    // XTASK-AFFECTED-EXAMPLES (no spec clause): an example no gate step runs (the bench examples, which `cargo xtask
    // bench` builds) keeps its crate's clippy only; a file that belongs to no example cannot be placed (FULL).
    #[test]
    fn direct_tier_keeps_clippy_only_for_examples_no_gate_step_runs() {
        for f in ["crates/boundary/examples/bench_mem.rs", "crates/boundary/examples/copy_sweep.rs"] {
            let s = tier(&[f], Tier::Direct);
            assert!(s.no_escalation() && s.clippy.contains_key("niji-boundary") && !s.example_steps && !needs_products(repo(), &s), "{f}: {s:?}");
        }
        let s = tier(&["crates/native/examples/no_such_module/x.rs"], Tier::Direct);
        assert!(s.train.iter().any(|w| w.contains("cannot place")), "{:?}", s.train);
    }

    // XTASK-AFFECTED-EXAMPLES (no spec clause): the steps come from the xtask sources: a module naming the example by
    // path, the `cargo xtask test` step calling that module and the command arm running the same function; a step
    // with no such arm is FULL, and a module no step calls (a bench runner) selects nothing.
    #[test]
    fn example_steps_follow_the_xtask_source_that_names_the_example() {
        let mut r = Repo { hdr_diff: None, xtask_diff: None, entry_diff: None, ..Repo::load(&root()) };
        let main = r#"
    t.time("demo-run", || demo_runner::go(root))?;
    t.time("lonely", || lonely::go(root))?;
        "demo-run" => demo_runner::go(&root),
        "benchy" => benchy::go(&root),
"#;
        r.xtask_texts = vec![
            ("xtask/src/main.rs".to_string(), main.to_string()),
            ("xtask/src/demo_runner.rs".to_string(), r#"const P: &str = "crates/native/examples/native_static.rs";"#.to_string()),
            ("xtask/src/benchy.rs".to_string(), r#"build("native_dynamic")"#.to_string()),
        ];
        let got = example_steps(&r, "crates/native", "crates/native/examples/native_static.rs").expect("placed");
        assert_eq!(got.keys().collect::<Vec<_>>(), ["demo-run"], "{got:?}");
        assert!(example_steps(&r, "crates/native", "crates/native/examples/native_dynamic.rs").expect("placed").is_empty(), "a module off the test steps");
        r.xtask_texts.push(("xtask/src/lonely.rs".to_string(), r#"build("native_dynamic")"#.to_string()));
        let err = example_steps(&r, "crates/native", "crates/native/examples/native_dynamic.rs").expect_err("no command runs the step alone");
        assert!(err.contains("`lonely` step"), "{err}");
    }

    // GATE-TIER-3b: an oracle diff prints its results: a change to printf's entry (or a module it names) reaches the tests
    // whose C support files call it.
    #[test]
    fn direct_tier_reaches_tests_whose_c_support_files_call_the_entry() {
        for f in ["crates/boundary/src/printf.rs", "crates/boundary/src/posix/s12_stdio.rs"] {
            let d = tier(&[f], Tier::Direct);
            assert!(d.tests.contains_key(&("niji".to_string(), "aio_products".to_string())), "{f}: {:?}", d.tests.keys().collect::<Vec<_>>());
        }
    }

    // GATE-TIER: the replay finds a failure outside the tier and passes one inside it; `--only` records are skipped.
    #[test]
    fn replay_reports_failures_outside_the_tier() {
        let repo = repo();
        let inside = "LOG a\nFILES crates/core/src/printf.rs\nFAILS FAILED: niji-products::text printf_products::x|STEP FAILED: test -p niji|\n";
        let (out, misses) = replay(repo, inside, Tier::Direct);
        assert_eq!(misses, 0, "{out}");
        let outside = "LOG b\nFILES crates/core/src/printf.rs\nFAILS FAILED: niji-boundary::s18_processes_symbols x|\nLOG c\nFILES \nFAILS FAILED: niji::y z|\n";
        let (out, misses) = replay(repo, outside, Tier::Direct);
        assert_eq!(misses, 1, "{out}");
        assert!(out.contains("MISS niji-boundary::s18_processes_symbols") && out.contains("c: no changed files"), "{out}");
        let (out, misses) = replay(repo, &format!("FLAKE s18_processes_symbols x\n{outside}"), Tier::Direct);
        assert!(misses == 0 && out.contains("1 outside but known flakes"), "{out}");
        let (_, misses) = replay(repo, "LOG d\nFILES Cargo.toml\nFAILS FAILED: niji::anything x|\n", Tier::Direct);
        assert_eq!(misses, 0, "a FULL selection covers everything");
    }

    #[test]
    fn every_posix_module_selects_its_own_section() {
        let repo = repo();
        for n in repo.nodes.iter().filter(|n| n.section.is_some() && !n.name.ends_with("_gen")) {
            let sec = n.section.unwrap_or(0);
            let file = format!("crates/boundary/src/posix/{}.rs", n.name);
            let s = select(repo, std::slice::from_ref(&file));
            let eligible = repo.dependents("niji-boundary");
            assert!(s.no_escalation(), "{file}");
            for c in repo.conf.iter().filter(|c| c.sections.contains(&sec)) {
                assert!(s.conf.contains_key(&c.name), "{file}: {} (section {sec}) not selected", c.name);
            }
            for t in repo.targets.iter().filter(|t| t.sections.contains(&sec) && eligible.contains(&t.krate)) {
                assert!(s.tests.contains_key(&(t.krate.clone(), t.name.clone())), "{file}: {} (section {sec}) not selected", t.name);
            }
        }
    }

    #[test]
    fn section_and_reference_extraction() {
        assert_eq!(sections_of("s12_stdio_clauses", ""), BTreeSet::from([12]));
        assert_eq!(sections_of("printf_products", "//! spec §12.6; D-7.10; s3_2_c_1_x; bars3_2
fn f() {} // §9"), BTreeSet::from([3, 7, 12]));
        let aliases = BTreeMap::from([("niji".to_string(), "niji".to_string()), ("niji_kernel".to_string(), "niji-kernel".to_string())]);
        let r = refs_of("use crate::{printf, fs::{dir}, stream as s};
use niji::{ctype, text::x};
use std::{fmt, mem};
mod hidden;
use niji_kernel::errno::Errno;
fn f() { let x = locale::get(); std::mem::swap(a, b); niji::time::now(); }
// whole::line
fn plain() {}", &aliases);
        let own = |m: &str| (None, m.to_string());
        let of = |c: &str, m: &str| (Some(c.to_string()), m.to_string());
        for want in [own("printf"), own("fs"), own("locale"), of("niji", "ctype"), of("niji", "text"), of("niji", "time"), of("niji-kernel", "errno")] {
            assert!(r.contains(&want), "{want:?} in {r:?}");
        }
        for not in ["hidden", "whole", "plain", "fmt", "mem", "s", "std", "x"] {
            assert!(!r.iter().any(|(_, m)| m == not), "{not} in {r:?}");
        }
    }

    // AFFECTED-TESTS-ONE-LOAD, D-X.160: `Repo::load` joins the references of closed texts instead of reading the joined text; for
    // every pair of these texts that are both closed, the union must be what the joined text gives, and each text that
    // a neighbour can change (a `use`, `mod`, `as` or path cut off by its end, a `::` at either end) must not be closed.
    // Trace: no spec clause (test-harness tooling; AFFECTED-TESTS-ONE-LOAD, D-X.160).
    #[test]
    fn closed_texts_join_by_the_union_of_their_references() {
        let aliases = BTreeMap::from([("niji".to_string(), "niji".to_string())]);
        let open = ["use crate::a", "use x::{y", "use a as", "mod", "q::", "::r::s;", "use niji::t::", "f(niji::", "use crate::{", "{ ::"];
        let closed = ["", "// only::comment", "use crate::b;", "c::d();", "niji::e::f();", "mod g;", "h", "use niji::{i, j::k};", "int use; z::w;", "x::y\n", "struct S;\n/* use */ m::n;"];
        for t in open {
            assert!(!refs_closed(t, &aliases).1, "{t:?} was taken as closed");
        }
        for t in closed {
            assert!(refs_closed(t, &aliases).1, "{t:?} was not taken as closed");
        }
        // Cases a cut-off text changes: the union would be wrong for them, which is why they are read whole.
        let joined = |a: &str, b: &str| refs_of(&format!("{a}\n{b}"), &aliases);
        let union = |a: &str, b: &str| refs_of(a, &aliases).into_iter().chain(refs_of(b, &aliases)).collect::<BTreeSet<_>>();
        for (a, b) in [("use crate::a", "b::c;"), ("q::", "r::s;"), ("h", "::r::s;"), ("mod", "c::d();"), ("use a as", "b; c::d();"), ("{ ::", "b::c;")] {
            assert_ne!(joined(a, b), union(a, b), "{a:?} + {b:?}: a case the closed test must keep whole");
        }
        for a in open.iter().chain(&closed) {
            for b in open.iter().chain(&closed) {
                let (ra, ca) = refs_closed(a, &aliases);
                let (rb, cb) = refs_closed(b, &aliases);
                if ca && cb {
                    let all: BTreeSet<Ref> = ra.into_iter().chain(rb).collect();
                    assert_eq!(all, joined(a, b), "{a:?} + {b:?}: both closed, but the union differs from the joined text");
                    assert!(refs_closed(&format!("{a}\n{b}"), &aliases).1, "{a:?} + {b:?}: joined closed texts are closed");
                }
            }
        }
    }

    // AFFECTED-TESTS-ONE-LOAD, D-X.160: on the tree itself, a target with support directories has the references of its whole
    // text (one target per distinct support set, so the check stays cheap; the fragments above cover the rule).
    // Trace: no spec clause (test-harness tooling; AFFECTED-TESTS-ONE-LOAD, D-X.160).
    #[test]
    fn a_target_s_references_are_those_of_its_whole_text() {
        let repo = repo();
        let aliases: BTreeMap<String, String> = repo.crates.iter().map(|c| (c.name.replace('-', "_"), c.name.clone())).collect();
        let mut seen = BTreeSet::new();
        let mut checked = 0;
        for t in repo.targets.iter().filter(|t| !t.support.is_empty()) {
            if seen.insert((t.krate.clone(), t.support.clone())) {
                assert_eq!(t.refs, refs_of(&t.text, &aliases), "{}::{} (support {:?}): references differ from its whole text's", t.krate, t.name, t.support);
                checked += 1;
            }
        }
        assert!(checked >= 2, "only {checked} targets with support directories: the check reads nothing");
    }

    // AFFECTED-TESTS-ONE-LOAD, D-X.160: a support file that is not closed (a `use` cut off by its end, which the next
    // file's tokens end) makes `Repo::load` read the target's whole text, as before: here the joined text names `m`
    // and not `z`, while the union of the parts would name `z` and not `m`. No target of the tree has such a part.
    // Trace: no spec clause (test-harness tooling; AFFECTED-TESTS-ONE-LOAD, D-X.160).
    #[test]
    fn a_small_tree_reads_a_cut_off_support_file_whole_and_counts_hubs() {
        let root = std::env::temp_dir().join(format!("xtask-oneload-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        for (f, text) in [
            ("Cargo.toml", "[workspace]\nmembers = [\"crates/a\"]\n"),
            ("crates/a/Cargo.toml", "[package]\nname = \"a\"\n"),
            ("crates/a/src/lib.rs", "pub mod m;\npub mod n;\nmod p;\nmod q;\n"),
            ("crates/a/src/m.rs", "pub fn f() {}\n"),
            ("crates/a/src/n.rs", "pub fn f() {}\n"),
            ("crates/a/src/p.rs", "use crate::m;\npub extern \"C\" fn e() { crate::m::f(); }\n"),
            ("crates/a/src/q.rs", "fn k() { a::n::f(); }\n"),
            ("crates/a/tests/t.rs", "mod sup;\n#[test]\nfn x() {}\n"),
            ("crates/a/tests/sup/one.rs", "pub fn g() {}\nuse crate::m"),
            ("crates/a/tests/sup/two.rs", "z::w;\n"),
        ] {
            let p = root.join(f);
            fs::create_dir_all(p.parent().expect("parent")).expect("mkdir");
            fs::write(&p, text).expect("write");
        }
        let repo = Repo::load(&root);
        let _ = fs::remove_dir_all(&root);
        let t = repo.targets.iter().find(|t| t.name == "t").expect("target t");
        assert_eq!(t.support, BTreeSet::from(["sup".to_string()]), "support of t");
        assert_eq!(t.refs, BTreeSet::from([(None, "m".to_string())]), "t's references are not those of its whole text (the union of its parts names z)");
        // The hub counts (named by a sixth of the nodes or entries): `m` only through `crate::m` (its own crate), `n`
        // only through `a::n`; the one entry, `e`, names `m`.
        let names = |xs: &BTreeSet<usize>| xs.iter().map(|&x| repo.nodes[x].name.clone()).collect::<BTreeSet<_>>();
        assert_eq!(names(&repo.hubs), BTreeSet::from(["m".to_string(), "n".to_string()]), "hubs");
        assert_eq!(names(&repo.entry_hubs), BTreeSet::from(["m".to_string()]), "entry hubs");
    }

    #[test]
    fn summary_matches_the_test_summary_format() {
        let log = "test result: ok. 10 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out; finished in 0.1s\ntest result: FAILED. 3 passed; 2 failed; 0 ignored; 0 measured; 0 filtered out\n---- foo::bar stdout ----\nconformance: 5 passed, 0 failed\n";
        let s = summary(log);
        assert!(s.starts_with("suites: 2 (1 ok, 1 failed); tests: 13 passed, 2 failed, 1 ignored"), "{s}");
        assert!(s.contains("FAILED: foo::bar") && s.contains("conformance: 5 passed"));
    }

    #[test]
    fn summary_keeps_each_errors_location() {
        let log = "error: unused variable: `x`\n  --> crates/core/src/a.rs:3:9\n   |\nerror[E0308]: mismatched types\n   --> crates/core/src/b.rs:7:1\n  --> crates/core/src/c.rs:1:1\nerror: unused variable: `x`\n  --> crates/core/src/d.rs:5:5\nerror: could not compile `niji`\n";
        let s = summary(log);
        assert!(s.contains("error: unused variable: `x` [crates/core/src/a.rs:3:9]\n"), "{s}");
        assert!(s.contains("error[E0308]: mismatched types [crates/core/src/b.rs:7:1]\n"), "{s}");
        assert!(s.contains("error: could not compile `niji`\n") && !s.contains("c.rs") && !s.contains("d.rs"), "{s}");
    }

    // GATE-VALIDATION-SH-TESTS (no spec clause: gate tooling): every `validation/wl_*.sh` script is either covered by a
    // self-test the gate runs or listed with a reason; every path the tables name exists; every self-test a row names
    // is one the FULL tier runs, and covers itself.
    #[test]
    fn every_validation_wl_script_is_mapped() {
        let root = root();
        let mut problems = Vec::new();
        for p in sorted_dir(&root.join("validation")) {
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or_default();
            if !(name.starts_with("wl_") && name.ends_with(".sh")) {
                continue;
            }
            let rel = format!("validation/{name}");
            let covered = validation_self_tests(&rel).is_some();
            let listed = VALIDATION_UNCOVERED.iter().any(|(s, _)| *s == rel);
            if covered == listed {
                problems.push(format!("{rel}: {}", if covered { "in both VALIDATION_COVERED and VALIDATION_UNCOVERED" } else { "no covering self-test and no VALIDATION_UNCOVERED row" }));
            }
        }
        let named = VALIDATION_COVERED.iter().flat_map(|(s, ts)| std::iter::once(*s).chain(ts.iter().copied())).chain(VALIDATION_UNCOVERED.iter().map(|(s, _)| *s)).chain(VALIDATION_SELF_TESTS.iter().copied());
        for s in named {
            if !root.join(s).is_file() {
                problems.push(format!("{s}: named in the validation tables but missing"));
            }
        }
        for (s, ts) in VALIDATION_COVERED {
            for t in ts.iter().filter(|t| !VALIDATION_SELF_TESTS.contains(t)) {
                problems.push(format!("{s}: self-test {t} is not in VALIDATION_SELF_TESTS"));
            }
        }
        for t in VALIDATION_SELF_TESTS {
            if !validation_self_tests(t).is_some_and(|ts| ts.contains(t)) {
                problems.push(format!("{t}: a self-test that does not select itself"));
            }
        }
        assert!(problems.is_empty(), "{}", problems.join("\n"));
    }

    // GATE-VALIDATION-SH-TESTS red-before-green: a change to the workload syscall verdict selected nothing (a
    // `Nothing` note); it now selects its three self-tests, in the direct tier, without escalating to FULL. An
    // uncovered validation script and a Rust source select no self-test.
    #[test]
    fn validation_script_changes_select_their_self_tests() {
        let d = tier(&["validation/wl_syscls.sh"], Tier::Direct);
        assert!(d.no_escalation(), "{:?}", d.full);
        assert_eq!(d.scripts.keys().map(String::as_str).collect::<Vec<_>>(), [VALIDATION_MTMEM_TEST, VALIDATION_RUN_TEST, VALIDATION_STATS_TEST]);
        assert!(d.tests.is_empty() && d.conf.is_empty() && !d.xtask_tests, "only the self-tests: {d:?}");
        let r = tier(&["validation/wl_run.sh"], Tier::Direct);
        assert_eq!(r.scripts.keys().map(String::as_str).collect::<Vec<_>>(), [VALIDATION_RUN_TEST]);
        for unrelated in ["validation/wl_gate.sh", "validation/README.md", "crates/core/src/lib.rs"] {
            assert!(tier(&[unrelated], Tier::Direct).scripts.is_empty(), "{unrelated} must select no validation self-test");
        }
    }

    // XTASK-AFFECTED-REVERSE ------------------------------------------------------------------------------------------

    fn branches(bs: &[(&str, &[&str])]) -> Vec<(String, Vec<String>)> {
        bs.iter().map(|(n, fs)| (n.to_string(), fs.iter().map(|f| f.to_string()).collect())).collect()
    }

    fn hit_names(a: &Attribution) -> Vec<&str> {
        a.hits.iter().map(|h| h.branch.as_str()).collect()
    }

    fn ids(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn reverse_attributes_a_test_to_the_one_branch_that_selects_it() {
        // Trace: no spec clause (test-harness tooling; XTASK-AFFECTED-REVERSE).
        let bs = branches(&[("docs", &["docs/x.md"]), ("printf", &["docs/y.md", "crates/core/src/printf.rs"])]);
        let (atts, full) = reverse(repo(), &ids(&["niji-products::text printf_products::x"]), &bs, Tier::Direct);
        assert_eq!(full, [false, false]);
        assert_eq!(hit_names(&atts[0]), ["printf"]);
        assert_eq!(atts[0].kind, "target");
        let h = &atts[0].hits[0];
        assert!(!h.full && h.reasons.len() == 1, "{h:?}");
        assert!(h.reasons[0].0 == "crates/core/src/printf.rs" && !h.reasons[0].1.is_empty() && !h.reasons[0].2, "{h:?}");
        let s = reverse_summary(Tier::Direct, &bs, &full, &atts);
        assert!(s.contains("niji-products::text printf_products::x: printf (high: crates/core/src/printf.rs)"), "{s}");
    }

    #[test]
    fn reverse_reports_every_branch_that_selects_the_test() {
        // Trace: no spec clause (test-harness tooling; XTASK-AFFECTED-REVERSE).
        let bs = branches(&[("a", &["crates/boundary/src/printf.rs"]), ("b", &["crates/boundary/src/posix/s12_stdio.rs"])]);
        let (atts, _) = reverse(repo(), &ids(&["FAILED: niji::aio_products t"]), &bs, Tier::Direct);
        assert_eq!(hit_names(&atts[0]), ["a", "b"], "{atts:?}");
        assert!(atts[0].hits.iter().all(|h| !h.full && h.reasons.len() == 1), "{atts:?}");
    }

    #[test]
    fn reverse_reports_a_test_no_branch_selects() {
        // Trace: no spec clause (test-harness tooling; XTASK-AFFECTED-REVERSE).
        let bs = branches(&[("a", &["crates/core/src/printf.rs"]), ("d", &["docs/x.md"])]);
        let (atts, full) = reverse(repo(), &ids(&["niji-boundary::s18_processes_symbols x"]), &bs, Tier::Direct);
        assert!(atts[0].hits.is_empty(), "{atts:?}");
        let j = reverse_json(Tier::Direct, &bs, &full, &atts);
        assert!(j.contains("\"branches\":[]") && j.contains("\"unattributed\":[\"niji-boundary::s18_processes_symbols x\"]"), "{j}");
        assert!(reverse_summary(Tier::Direct, &bs, &full, &atts).contains("s18_processes_symbols x: no branch selects it"));
    }

    #[test]
    fn reverse_flags_full_escalation_as_low_confidence() {
        // Trace: no spec clause (test-harness tooling; XTASK-AFFECTED-REVERSE).
        let bs = branches(&[("cargo", &["Cargo.toml"]), ("printf", &["crates/core/src/printf.rs"]), ("mixed", &["Cargo.toml", "crates/core/src/printf.rs"])]);
        let (atts, full) = reverse(repo(), &ids(&["niji-products::text printf_products::x", "niji-boundary::s18_processes_symbols x"]), &bs, Tier::Direct);
        assert_eq!(full, [true, false, true]);
        assert_eq!(hit_names(&atts[0]), ["cargo", "printf", "mixed"]);
        let [cargo, printf, mixed] = &atts[0].hits[..] else { panic!("{atts:?}") };
        assert!(cargo.full && cargo.reasons.len() == 1 && cargo.reasons[0].2 && cargo.reasons[0].1.starts_with("FULL: Cargo.toml"), "{cargo:?}");
        assert!(!printf.full, "{printf:?}");
        // A specific reason next to an escalation: high confidence, both reasons kept.
        assert!(!mixed.full && mixed.reasons.len() == 2 && mixed.reasons.iter().filter(|r| r.2).count() == 1, "{mixed:?}");
        // A test only the FULL escalations reach: every claim is low confidence.
        assert_eq!(hit_names(&atts[1]), ["cargo", "mixed"]);
        assert!(atts[1].hits.iter().all(|h| h.full), "{atts:?}");
        let j = reverse_json(Tier::Direct, &bs, &full, &atts);
        assert!(j.starts_with("{\"version\":1,\"tier\":\"direct\",\"branches\":[{\"name\":\"cargo\",\"files\":1,\"full\":true},"), "{j}");
        assert!(j.contains("{\"branch\":\"cargo\",\"confidence\":\"low\",\"full\":true,\"reasons\":[{\"file\":\"Cargo.toml\",\"rule\":\"FULL: Cargo.toml"), "{j}");
        assert!(j.contains("\"unattributed\":[]"), "{j}");
        let s = reverse_summary(Tier::Direct, &bs, &full, &atts);
        assert!(s.contains("escalating to FULL (select everything, low confidence): cargo, mixed") && s.contains("cargo (low: FULL)"), "{s}");
    }

    /// The test oracle: membership read straight from the forward selection's maps (what `run_selection` runs).
    fn forward_runs(sel: &Selection, id: &str) -> bool {
        if !sel.full.is_empty() {
            return true;
        }
        if let Some(n) = id.strip_prefix("conformance:") {
            return sel.conf.contains_key(n);
        }
        let bin = id.split(' ').next().unwrap_or_default();
        if bin.starts_with("xtask") {
            return sel.xtask_tests || sel.xtask_narrowed();
        }
        match bin.split_once("::") {
            Some((c, t)) => sel.tests.contains_key(&(c.to_string(), t.to_string())),
            None => sel.libs.contains_key(bin),
        }
    }

    // Forward and reverse agree: over several file sets, a one-branch reverse attributes a test exactly when the forward
    // selection of that set runs it, and each claim is explained by a single file (the rules are per file).
    #[test]
    fn reverse_agrees_with_forward_over_file_sets() {
        // Trace: no spec clause (test-harness tooling; XTASK-AFFECTED-REVERSE).
        let r = repo();
        let conf = format!("conformance/c/{}.c", r.conf.first().map(|c| c.name.as_str()).unwrap_or("x"));
        let sets: Vec<Vec<&str>> = vec![
            vec!["crates/core/src/printf.rs"],
            vec!["crates/boundary/src/printf.rs", "docs/x.md"],
            vec!["crates/boundary/src/posix/s12_stdio.rs", "crates/core/src/printf.rs"],
            vec![conf.as_str()],
            vec!["xtask/src/policy.rs"],
            vec!["docs/x.md"],
            vec!["Cargo.toml"],
        ];
        // GATE-DEV-NO-FULL: attribution keeps an escalation FULL, so the oracle reads the selection before the train.
        let forward: Vec<Selection> = sets.iter().map(|s| select_with(r, &s.iter().map(|f| f.to_string()).collect::<Vec<_>>(), false, Tier::Direct, false)).collect();
        let mut cands: BTreeSet<String> = BTreeSet::from(["xtask::bin/xtask t".to_string(), "niji-boundary::s18_processes_symbols x".to_string()]);
        for sel in &forward {
            cands.extend(sel.tests.keys().map(|(c, t)| format!("{c}::{t} x")));
            cands.extend(sel.libs.keys().map(|c| format!("{c} x")));
            cands.extend(sel.conf.keys().map(|n| format!("conformance:{n}")));
        }
        let cands: Vec<String> = cands.into_iter().collect();
        let mut seen = (0, 0);
        for (set, sel) in sets.iter().zip(&forward) {
            let (atts, _) = reverse(r, &cands, &branches(&[("b", set)]), Tier::Direct);
            for a in &atts {
                let want = forward_runs(sel, &a.test);
                assert_eq!(!a.hits.is_empty(), want, "{set:?}: {}", a.test);
                if want {
                    seen.0 += 1;
                    assert!(a.hits[0].reasons.iter().all(|(f, _, _)| set.contains(&f.as_str())), "{set:?}: {a:?}");
                } else {
                    seen.1 += 1;
                }
            }
        }
        assert!(seen.0 > 0 && seen.1 > 0, "the sets must both select and leave out tests: {seen:?}");
    }

    #[test]
    fn reverse_arguments_and_failed_ids() {
        // Trace: no spec clause (test-harness tooling; XTASK-AFFECTED-REVERSE).
        let o = opts(&["--reverse", "--failed", "niji::a x", "niji b", "--branch", "one=l1", "--failed", "xtask::bin/xtask y", "--tier", "wide"]).unwrap();
        assert_eq!(o.mode(), Some(Mode::List));
        assert_eq!(o.failed, ["niji::a x", "niji b", "xtask::bin/xtask y"]);
        assert_eq!(o.branches, [("one".to_string(), "l1".to_string())]);
        assert_eq!(o.tier, Tier::Wide);
        assert!(opts(&["--reverse", "--run"]).is_err());
        assert!(opts(&["--reverse", "--files", "a.rs"]).is_err());
        assert!(opts(&["--branch", "a=b"]).is_err(), "--branch needs --reverse");
        assert!(opts(&["--reverse", "--branch", "noeq"]).is_err());
        assert!(opts(&["--reverse", "--branch", "a=x", "--branch", "a=y"]).is_err());
        assert!(opts(&["--help"]).unwrap().help);
        let log = "suites: 3 (2 ok, 1 failed)\nFAILED: niji::a x\nSTEP FAILED: test -p niji\nconformance FAILED: prog: killed by signal 6\nFAILED: niji::a x\n";
        assert_eq!(failed_ids_of(log), ["niji::a x", "conformance:prog"]);
        assert_eq!(FailedId::parse("FAILED: niji::a x"), FailedId::Target("niji".into(), "a".into()));
        assert_eq!(FailedId::parse("niji-mem x"), FailedId::Lib("niji-mem".into()));
        assert_eq!(FailedId::parse("xtask::bin/xtask t"), FailedId::Xtask);
        assert_eq!(FailedId::parse("conformance FAILED: prog: why"), FailedId::Conf("prog".into()));
        assert_eq!(branch_files("# c\n\na/b.rs\n  c.rs \n"), ["a/b.rs", "c.rs"]);
        assert_eq!(json_str("a\"b\\\n\u{1}"), "\"a\\\"b\\\\\\n\\u0001\"");
        assert!(REVERSE_HELP.contains("\"confidence\":\"high|low\"") && USAGE.contains("--reverse"));
    }

    #[test]
    fn the_iconv_names_header_and_the_encoding_reference_map_to_their_tests() {
        // AFFECTED-COVERAGE (#7313): both escalated to FULL before.
        let h = tier(&["csys/util/iconv-names.h"], Tier::Direct);
        assert!(h.no_escalation() && h.train.is_empty(), "{:?} {:?}", h.full, h.train);
        assert!(h.tests.contains_key(&("niji".to_string(), "iconv_cmd_names".to_string())) && h.xtask_cmds.contains("so"));
        let r = tier(&["spec/encoding/reference/BIG5.tsv"], Tier::Direct);
        assert!(r.no_escalation() && r.train.is_empty(), "{:?} {:?}", r.full, r.train);
        assert!(r.gen_prechecks.contains("encodings-gen-check") && r.libs.contains_key("niji"), "{:?}", r.libs);
        assert!(!tier(&["csys/util/iconv-names.h"], Tier::Full).no_escalation(), "--tier full stays FULL");
    }

    #[test]
    fn a_feature_test_set_runs_where_its_files_change() {
        // AFFECTED-COVERAGE: the loader's unit tests (feature `ld`) no ordinary pass builds.
        for (f, set) in [("crates/boundary/src/ld/image.rs", "niji-boundary+ld"), ("crates/boundary/tests/machine_scanners.rs", "niji-boundary+portable-scan"), ("crates/math/src/stats.rs", "niji-math+fastpath-stats"), ("fuzz/src/lib.rs", "niji-fuzz")] {
            assert!(tier(&[f], Tier::Direct).test_sets.contains_key(set), "{f} selects {set}");
        }
        assert!(tier(&["crates/core/src/printf.rs"], Tier::Direct).test_sets.is_empty());
    }

    #[test]
    fn niji_boundary_tests_get_the_second_pass_whatever_selected_them() {
        // AFFECTED-COVERAGE: a niji change selecting boundary targets ran them as host processes only.
        assert!(second_pass(false, "niji-boundary", &["s03_memory_symbols"]) && second_pass(false, "niji-boundary", &[]));
        assert!(!second_pass(false, "niji", &["printf_rules"]) && second_pass(false, "niji", &["s07_stdio_clauses"]));
        assert!(second_pass(true, "niji-math", &[]) && !second_pass(true, "niji-legacy", &[]) && !second_pass(false, "niji-math", &[]));
    }

    #[test]
    fn the_native_pass_runs_only_the_listed_products_targets() {
        // no spec clause: gate tooling (PASS2-PRODUCTS-ONCE, D-X.161), not libc behaviour.
        let ts = ["aio_products", "timers_products", "s03_memory_clauses", "printf_rules"];
        assert_eq!(pass_targets(0, "niji", &ts), ts, "the first pass runs every selected target");
        assert_eq!(pass_targets(1, "niji", &ts), ["timers_products", "s03_memory_clauses", "printf_rules"]);
        // The area modules of niji-products: the listed ones by module, the rest of their area first pass only.
        let image = ["cold_bss_products", "hot_text_products", "heap_meta_products", "tool_symtab_products"];
        assert_eq!(pass_targets(1, crate::products_area::PACKAGE, &image), ["hot_text_products", "heap_meta_products"]);
        assert_eq!(pass_targets(1, "niji", &["hot_text_products"]), [""; 0], "the module name in another crate is not the listed module");
        assert_eq!(pass_targets(2, "niji", &ts), ["s03_memory_clauses"], "the interposed pass runs the suite's targets only");
        assert_eq!(pass_targets(1, "niji-math", &["special_cr", "complex_products", "fast64"]), ["fast64"]);
    }

    #[test]
    fn the_native_pass_runs_the_first_shard_only_of_the_listed_kernel_sweeps() {
        // no spec clause: gate tooling (PASS2-KERNEL-SHARD0, D-X.167), not libc behaviour.
        let ts = ["strstr_find", "heap_threads"];
        let native = pass_filter(1, true, "niji-boundary", &ts);
        assert_eq!(native, crate::nextest::later_shards_filter("niji-boundary", &ts));
        assert!(native.len() == 2 && native[1].contains("m_16_to_31") && !native[1].contains("small_compare"), "{native:?}");
        assert!(pass_filter(0, true, "niji-boundary", &ts).is_empty(), "the first pass runs every shard");
        assert!(pass_filter(2, true, "niji-boundary", &ts).is_empty() && pass_filter(1, false, "niji-boundary", &ts).is_empty());
        assert!(pass_filter(1, true, "niji-boundary", &["heap_threads"]).is_empty());
    }

    const ENTRY_TEXT: &str = "//! doc\n#![allow(non_camel_case_types)]\n\n#[repr(C, align(4))]\n#[derive(Clone, Copy)]\npub struct div_t {\n    pub quot: i32,\n    pub rem: i32,\n}\n\n#[repr(C)]\n#[derive(Clone, Copy)]\npub struct outer {\n    pub d: [div_t; 2],\n}\n\n#[repr(transparent)]\n#[derive(Clone, Copy)]\npub struct wrap(pub u32);\n";

    fn entries(text: &str, hunks: &str) -> Option<Vec<String>> {
        let f = "crates/abi/src/layout.rs";
        entry_change(&diff_of(f, hunks), f, text).map(|s| s.into_iter().collect())
    }

    #[test]
    fn entry_table_diffs_tell_entries_from_code() {
        // no spec clause: AFFECTED-LAYOUT-ROWS. Entries only: the changed entries and the entries containing them.
        let v = |s: &[&str]| Some(s.iter().map(|x| x.to_string()).collect::<Vec<_>>());
        assert_eq!(entries(ENTRY_TEXT, "@@ -8 +8 @@\n-    pub rem: u32,\n+    pub rem: i32,\n"), v(&["div_t", "outer"]), "a member, and the entry holding it");
        assert_eq!(entries(ENTRY_TEXT, "@@ -4 +4 @@\n-#[repr(C, align(8))]\n+#[repr(C, align(4))]\n"), v(&["div_t", "outer"]), "an attribute belongs to the entry after it");
        assert_eq!(entries(ENTRY_TEXT, "@@ -15,0 +16,4 @@\n+\n+#[repr(transparent)]\n+#[derive(Clone, Copy)]\n+pub struct wrap(pub u32);\n"), v(&["wrap"]), "an added entry");
        assert_eq!(entries(ENTRY_TEXT, "@@ -20,6 +19,0 @@\n-\n-#[repr(C)]\n-#[derive(Clone, Copy)]\n-pub union gone {\n-    pub x: [u8; 4],\n-}\n"), v(&["gone"]), "a removed entry (found in the rebuilt base text)");
        assert_eq!(entries(ENTRY_TEXT, "@@ -9,0 +10 @@\n-    pub old: u8,\n"), None, "a `-` line without its `@@` count is not a -U0 hunk of this text");
        assert_eq!(entries(ENTRY_TEXT, "@@ -9 +8,0 @@\n-    pub old: u8,\n"), v(&["div_t", "outer"]), "a removed member");
        assert_eq!(entries(ENTRY_TEXT, "@@ -1 +1 @@\n-//! old\n+//! doc\n"), v(&[]), "a comment changes no entry");
        // Anything else: None (the module's selection, as before).
        assert_eq!(entries(ENTRY_TEXT, "@@ -2 +2 @@\n-#![allow(dead_code)]\n+#![allow(non_camel_case_types)]\n"), None, "an inner attribute");
        let n = ENTRY_TEXT.replace("[div_t; 2]", "[div_t; N]");
        assert_eq!(entries(&n, "@@ -14 +14 @@\n-    pub d: [div_t; 2],\n+    pub d: [div_t; N],\n"), None, "a length that is a constant other code may share");
        let e = ENTRY_TEXT.replace("[div_t; 2]", "[div_t; 1 + 1]");
        assert_eq!(entries(&e, "@@ -14 +14 @@\n-    pub d: [div_t; 2],\n+    pub d: [div_t; 1 + 1],\n"), None, "a const expression in an entry-looking line");
        let m = ENTRY_TEXT.replace("    pub rem: i32,", "    pub rem: pick!(i32),");
        assert_eq!(entries(&m, "@@ -8 +8 @@\n-    pub rem: i32,\n+    pub rem: pick!(i32),\n"), None, "a macro in an entry-looking line");
        let c = format!("{ENTRY_TEXT}pub const LEN: usize = 2;\n");
        assert_eq!(entries(&c, "@@ -19,0 +20 @@\n+pub const LEN: usize = 2;\n"), None, "a constant other code uses");
        let i = ENTRY_TEXT.replace("pub struct wrap(pub u32);\n", "pub struct wrap(pub u32);\nimpl wrap {\n}\n");
        assert_eq!(entries(&i, "@@ -19,0 +20,2 @@\n+impl wrap {\n+}\n"), None, "code (an impl block)");
        assert_eq!(entries(ENTRY_TEXT, "@@ -8 +8 @@\n-    pub rem: u32,\n+    pub rem: i64,\n"), None, "a stale diff (its + line is not the text's)");
        let f = "crates/abi/src/layout.rs";
        assert!(entry_change(&format!("diff --git a/{f} b/{f}\nnew file mode 100644\n--- /dev/null\n+++ b/{f}\n@@ -0,0 +1 @@\n+//! doc\n"), f, ENTRY_TEXT).is_none(), "a new file");
        assert!(entry_change(&diff_of("crates/abi/src/pack.rs", "@@ -1 +1 @@\n-//! x\n+//! doc\n"), f, ENTRY_TEXT).is_none(), "no section for the file");
        assert!(names_word("use x::{div_t, outer};", "div_t") && !names_word("struct_div_t2", "div_t") && !names_word("div_tx", "div_t"));
    }

    #[test]
    fn an_entries_only_layout_change_selects_by_its_entries() {
        // no spec clause: AFFECTED-LAYOUT-ROWS. The real table: `div_t` as if added. Its namers are selected, not the
        // sections of every module naming `layout`; a diff touching code keeps the module's selection.
        let f = "crates/abi/src/layout.rs";
        let module = tier(&[f], Tier::Direct);
        let mut r = Repo { hdr_diff: None, xtask_diff: None, entry_diff: None, ..Repo::load(&root()) };
        let text = r.entry_texts[f].clone();
        let lines: Vec<&str> = text.lines().collect();
        let open = lines.iter().position(|l| *l == "pub struct div_t {").expect("div_t in the table");
        let (first, close) = (open - 2, open + lines[open..].iter().position(|l| *l == "}").expect("its end"));
        let plus: String = lines[first..=close].iter().map(|l| format!("+{l}\n")).collect();
        r.entry_diff = Some(diff_of(f, &format!("@@ -{first},0 +{},{} @@\n{plus}", first + 1, close - first + 1)));
        assert_eq!(r.entry_change(f).map(|s| s.into_iter().collect::<Vec<_>>()), Some(vec!["div_t".to_string()]));
        let s = select_tier(&r, &[f.to_string()], Tier::Direct);
        assert!(s.notes.iter().any(|n| n.contains("entries only")), "{:?}", s.notes);
        assert!(s.tests.keys().all(|k| module.tests.contains_key(k)) && s.conf.keys().all(|k| module.conf.contains_key(k)), "a subset of the module's selection");
        assert!(s.tests.len() < module.tests.len(), "narrower: {} of {}", s.tests.len(), module.tests.len());
        assert!(!s.tests.values().chain(s.conf.values()).any(|w| w.contains("one-hop users")), "no section of the module's users");
        assert!(!s.libs.values().any(|w| w.contains("depends on `niji-abi`")), "no dependents' unit tests by the bounded set");
        for (k, t) in LAYOUT_TESTS {
            assert!(s.tests.contains_key(&(k.to_string(), t.to_string())), "start-up layout test {k}::{t} kept");
        }
        assert!(s.tests.contains_key(&("niji-abi".to_string(), "appendix_c_layouts".to_string())), "the layout test names the entry");
        // Code in the same table: the module's selection, as before.
        let allow = lines.iter().position(|l| l.starts_with("#![allow(")).expect("inner attribute");
        r.entry_diff = Some(diff_of(f, &format!("@@ -{0} +{0} @@\n-#![allow(dead_code)]\n+{1}\n", allow + 1, lines[allow])));
        assert!(r.entry_change(f).is_none());
        let s = select_tier(&r, &[f.to_string()], Tier::Direct);
        assert_eq!(s.tests.keys().collect::<Vec<_>>(), module.tests.keys().collect::<Vec<_>>(), "code: the module's selection");
        // The wide tier is unchanged by the entries.
        r.entry_diff = Some(diff_of(f, &format!("@@ -{first},0 +{},{} @@\n{plus}", first + 1, close - first + 1)));
        assert_eq!(select_tier(&r, &[f.to_string()], Tier::Wide).tests.len(), tier(&[f], Tier::Wide).tests.len());
        // A test file of the crate selects its own target, not the dependents' unit tests.
        let t = tier(&["crates/abi/tests/appendix_c_layouts.rs"], Tier::Direct);
        assert!(t.libs.keys().all(|k| k == "niji-abi"), "{:?}", t.libs);
    }

    #[test]
    fn an_xtask_only_change_builds_the_products_its_tests_run() {
        // no spec clause: AFFECTED-LAYOUT-ROWS (its gate on a role with cleared products: the transcripts ran no
        // program). This module alone selects the xtask tests and nothing that needs products; the transcripts do.
        let (r, s) = sel(&["xtask/src/affected.rs"]);
        assert!(s.xtask_tests && !needs_products(r, &s), "{s:?}");
        assert!(builds_products(&root(), r, &s, false), "the xtask targets that run products get them");
        let (r, none) = sel(&["handoff/AFFECTED-COVERAGE.md"]);
        assert!(!none.xtask_tests && !builds_products(&root(), r, &none, false), "docs: no products");
    }

    // no spec clause (PLANTS-PRODUCTS-ONCE): whether the unit tests a plant's `cargo test` selects may read the
    // products: xtask's by the per-test rule and libtest's filters, another package's by its sources, an unknown or
    // unnamed package always
    #[test]
    fn unit_tests_may_read_products_follows_the_unit_rule() {
        let t = std::env::temp_dir().join(format!("affected-unit-reads.{}", std::process::id()));
        let _ = fs::remove_dir_all(&t);
        for d in ["xtask/src", "crates/pure/src", "crates/reads/src", "crates/empty"] {
            fs::create_dir_all(t.join(d)).unwrap();
        }
        fs::write(t.join("Cargo.toml"), "[workspace]\nmembers = [\"crates/pure\", \"crates/reads\", \"crates/empty\"]\n").unwrap();
        for c in ["pure", "reads", "empty"] {
            fs::write(t.join(format!("crates/{c}/Cargo.toml")), format!("[package]\nname = \"{c}\"\n")).unwrap();
        }
        fs::write(t.join("crates/pure/src/lib.rs"), "pub fn f() {}\n").unwrap();
        fs::write(t.join("crates/reads/src/lib.rs"), "const P: &str = \"libc.a\";\n").unwrap();
        // Built at run time: this file's own text must not name the products (the scan reads it too).
        let reads = format!("mod tests {{\n#[test]\nfn reads_them() {{ let p = root.{}(\"target/{}/lib\"); }}\n#[test]\nfn pure_one() {{}}\n}}\n", "join", "niji");
        fs::write(t.join("xtask/src/a.rs"), reads).unwrap();
        let repo = Repo::load(&t);
        let f = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<String>>();
        let may = |k: Option<&str>, filters: &[String], exact: bool| unit_tests_may_read_products(&t, &repo, k, filters, exact);
        assert!(may(Some("xtask"), &[], false), "all of xtask's unit tests");
        assert!(may(Some("xtask"), &f(&["reads"]), false));
        assert!(may(Some("xtask"), &f(&["pure_one", "reads_them"]), true));
        assert!(!may(Some("xtask"), &f(&["pure"]), false));
        assert!(!may(Some("xtask"), &f(&["reads"]), true), "--exact: a whole name");
        // libtest matches the whole path (`a::tests::reads_them`), modules included.
        for sel in ["a::", "a::tests::reads", "a::tests", "::tests::", "ts::rea", "a:", "tests", "a::tests::reads_them"] {
            assert!(may(Some("xtask"), &f(&[sel]), false), "{sel}");
        }
        assert!(may(Some("xtask"), &f(&["a::tests::reads_them"]), true));
        for sel in ["b::", "a::other::reads", "a::tests::pure", "tests::x"] {
            assert!(!may(Some("xtask"), &f(&[sel]), false), "{sel}");
        }
        assert!(!may(Some("xtask"), &f(&["b::tests::reads_them"]), true));
        assert!(!may(Some("pure"), &[], false));
        assert!(may(Some("reads"), &f(&["anything"]), false));
        assert!(may(Some("empty"), &[], false), "no sources: unsure");
        assert!(may(Some("unknown"), &[], false) && may(None, &[], false));
        let _ = fs::remove_dir_all(&t);
    }
}
