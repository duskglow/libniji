//! The class of one changed path, the tables behind it and the entries-only diff of a generated table.

use super::*;

pub(super) enum Class {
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
    /// GATE-XTASK-SELECTION: a module of [`XTASK_STEPS`]: the gate steps it implements, the xtask unit tests, clippy
    /// and `cargo xtask static`.
    XtaskStep(&'static XtaskStep),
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
pub(super) fn mathtools_feeds(path: &str) -> Option<Feeds> {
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

pub(super) const MATH_EXPORTS_CRATE: &str = "niji-boundary";
pub(super) const MATH_CRATE: &str = "niji-math";
pub(super) const MATH_TSV: &str = "crates/boundary/src/posix/s10_math.tsv";
pub(super) const MATH_GEN: &str = "crates/boundary/src/posix/s10_math_gen.rs";
pub(super) const MATH_FITS: &str = "crates/math/fits/";
pub(super) const MATH_TABLES_GEN: &str = "crates/mathtools/src/tables.rs";

/// XTASK-AFFECTED-MATH-2: the fit files of the tree, `crates/math/fits/<name>.fit` (no subdirectory).
pub(super) fn fit_files(root: &Path) -> BTreeSet<String> {
    let Ok(dir) = fs::read_dir(root.join(MATH_FITS)) else { return BTreeSet::new() };
    dir.filter_map(Result::ok).filter_map(|e| e.file_name().into_string().ok()).filter(|n| n.ends_with(".fit")).map(|n| format!("{MATH_FITS}{n}")).collect()
}

/// XTASK-AFFECTED-MATH (ruling #3188): the generated math files that map to the math suites instead of FULL. Only these
/// exact files: the math fits (`crates/math/fits/`), any other `*_gen.rs` and a file in a subdirectory of `coeffs/` or
/// `adapter/` keep escalating. `cargo xtask math-gen --check` / `tables --check` prove the generated files match their
/// inputs; the selected suites prove what the exports do. XTASK-AFFECTED-MATH-2 (ruling #3204): a fit file
/// `crates/math/fits/<name>.fit` (not a subdirectory, not the `.py` table scripts) and exactly the tables generator
/// `crates/mathtools/src/tables.rs` map too (`remez --check` / `tables --check` / `kernel-index --check`).
pub(super) fn math_class(path: &str) -> Option<Class> {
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
pub(super) const XTASK_AUDITS: &[(&str, &[&str])] = &[
    ("xtask/src/policy.rs", &[]),
    // The one-engine rules, run by policy.rs's purity (as policy.rs: every selection).
    ("xtask/src/engine_lint.rs", &[]),
    ("xtask/src/forkalloc.rs", &["fork-locks"]),
    ("xtask/src/mode_reads.rs", &["mode-reads", "alloc-grant"]),
    ("xtask/src/fs_order.rs", &[]),
    ("xtask/src/trust_open.rs", &[]),
    // `cargo xtask plants` only (ruling #2993): no other command or gate step runs it.
    ("xtask/src/plants.rs", &[]),
    // PLANTS-REBUILD-ONLY-NEEDED: the test-reach walk of `cargo xtask plants`, used by it only.
    ("xtask/src/plants/reach.rs", &[]),
    // PLANTS-COPY-RESET-OUTPUTS: the copy's reset after each plant, used by `cargo xtask plants` only.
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
pub(super) const XTASK_TOOLS: &[(&str, &str)] = &[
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
    ("health", "the code-health signals and ratchet (static: health-sites; precheck: health through main.rs)"),
    // UTIL-HARNESS: the utilities' transcript harness; its own tests are the xtask unit tests and xtask/tests/transcripts.rs.
    ("transcript", "`cargo xtask transcript`, the utilities' transcript harness, not a gate step"),
];

/// GATE-XTASK-SELECTION (D-X.262): an xtask module that implements gate steps and nothing else: the cheap steps
/// (`precheck::CHEAP_STEPS` names, run first as prechecks) and the commands (`cargo xtask <c>`) that run its code.
pub struct XtaskStep {
    pub module: &'static str,
    pub checks: &'static [&'static str],
    pub cmds: &'static [&'static str],
    pub why: &'static str,
}

/// GATE-XTASK-SELECTION: the xtask modules whose code only their own steps run. A change to one selects those steps,
/// the xtask unit tests, clippy and `cargo xtask static`, not FULL: a generator's `--check` proves the committed output
/// still follows from it (a changed output is a changed file with its own mapping), a check command runs the check.
/// The unit test `step_modules_reach_only_their_steps` holds each row to it: a module is named only by `main.rs` (its
/// dispatch arm or its `cheap_step` arms), this command, a tool or audit module, a row whose steps it lists too, or an
/// [`XTASK_STEP_USES`] row. Shared code (`main.rs`, the runners, the product build and what it calls, the selection)
/// stays FULL.
pub(super) const XTASK_STEPS: &[XtaskStep] = &[
    XtaskStep { module: "csys", checks: &["csys-gen-check"], cmds: &[], why: "the csys generator (csys-gen-check)" },
    XtaskStep { module: "encodings", checks: &["encodings-gen-check"], cmds: &[], why: "the encodings generator (encodings-gen-check)" },
    XtaskStep { module: "encodings_cjk", checks: &["encodings-gen-check"], cmds: &[], why: "the CJK part of the encodings generator (encodings-gen-check)" },
    XtaskStep { module: "langinfo", checks: &["locale-gen-check"], cmds: &[], why: "the locale data generator (locale-gen-check)" },
    XtaskStep { module: "trace", checks: &["stubs", "trace"], cmds: &[], why: "the clause traceability check (trace; stubs ends with it)" },
    XtaskStep { module: "rust_dylib", checks: &[], cmds: &["rust-dylib"], why: "the Rust dylib step (`cargo xtask rust-dylib`, on the products)" },
    XtaskStep { module: "time_bounds", checks: &[], cmds: &["time-bounds"], why: "the elapsed-time assertion check (`cargo xtask time-bounds`)" },
    XtaskStep { module: "memos", checks: &[], cmds: &["memo-sites"], why: "the memo-site check (`cargo xtask memo-sites`)" },
    XtaskStep { module: "abi_types", checks: &[], cmds: &["abi-types"], why: "the type and value tables check (`cargo xtask abi-types`)" },
    XtaskStep { module: "callsites", checks: &[], cmds: &["callsites"], why: "the call-site tables check (`cargo xtask callsites`)" },
    XtaskStep { module: "visibility", checks: &[], cmds: &["visibility", "callsites"], why: "the visibility tables check (`cargo xtask visibility`; callsites calls it)" },
];

/// GATE-XTASK-SELECTION: the row of the xtask module `path` belongs to.
pub(super) fn xtask_step(path: &str) -> Option<&'static XtaskStep> {
    let m = xtask_module(path)?;
    XTASK_STEPS.iter().find(|s| s.module == m)
}

/// GATE-XTASK-SELECTION: the uses of an [`XTASK_STEPS`] module from a module outside the table that run only that
/// module's own steps: (user, step module, why). Read by the unit test only.
#[cfg(test)]
pub(super) const XTASK_STEP_USES: &[(&str, &str, &str)] = &[
    ("spec", "trace", "`spec::stubs` ends with `trace::run`, the trace step; `stubs` is in the row's checks"),
];

/// XTASK-AFFECTED-XTASK: the uses of an [`XTASK_TOOLS`] module from a module that escalates to FULL, each a call that
/// only a check of `cargo xtask static` or `cargo xtask precheck` makes, never a step of the full gate: (user, tool
/// module, why). Read by the unit test only.
#[cfg(test)]
pub(super) const XTASK_TOOL_USES: &[(&str, &str, &str)] = &[
    ("math", "kernel_index", "`math::run_tables` ends with the kernel index (KERNELS.md, a view), which static runs as tables-fresh"),
    ("math", "records", "the same call's `records::in_place_env` switch"),
    ("trace", "records", "`trace::run` reads the decision ids; static runs trace"),
    ("precheck", "records", "`train_owned_verdict` reads the views for its note's hint; only `cargo xtask precheck` runs it, and its test is an xtask unit test"),
    ("coverage", "fuzz", "the fuzz library's test set runs on the fuzz workspace's pinned nightly (`fuzz::nightly_cargo`), as the gate's fuzz-check does"),
];

/// Is `path` the source `file` or, for an xtask file `xtask/src/<m>.rs`, a file of its module (`xtask/src/<m>/`)?
/// The rules below name a module by its root file.
pub(super) fn in_xtask_file(file: &str, path: &str) -> bool {
    file == path || (file.starts_with("xtask/src/") && xtask_module(path).is_some() && xtask_module(file) == xtask_module(path))
}

/// The xtask module a source path belongs to: `xtask/src/<m>.rs` or `xtask/src/<m>/...` gives `<m>`.
pub(super) fn xtask_module(path: &str) -> Option<&str> {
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
pub(super) const VALIDATION_RUN_TEST: &str = "validation/wl_run_test.sh";
pub(super) const VALIDATION_STATS_TEST: &str = "validation/wl_stats_test.sh";
pub(super) const VALIDATION_MTMEM_TEST: &str = "validation/wl_mtmem_test.sh";
/// WL-PREP-RELEASE-PROFILE: the products profile and cache key of `wl_lock.sh` (a stand-in `cargo`, no build; 0.1 s).
pub(super) const VALIDATION_LOCK_TEST: &str = "validation/wl_lock_test.sh";
/// WL-DYNAMIC-GATE (D-X.141): the INVIOLABLE workload verdict, its held rows' ratchet and wl_count's call of it
/// (fixture logs, no build; under a second).
pub(super) const VALIDATION_VERDICT_TEST: &str = "validation/wl_verdict_test.sh";
/// WL-NIGHTLY-1121: the kit table's output column against wl_known_diffs.tsv (fixture rows, no build; under a second).
pub(super) const VALIDATION_KITS_TEST: &str = "validation/wl_kits_test.sh";
/// MEASURE-LOADER-PROOF: the check that libniji's loader starts a measured dynamic program (builds the tool and host
/// programs with cc; with target/niji built, also libniji's loader against the host's; about a second).
pub(super) const VALIDATION_LOADER_PROOF_TEST: &str = "validation/loader_proof_test.sh";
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
pub(super) const VALIDATION_COVERED: &[(&str, &[&str])] = &[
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
pub(super) const VALIDATION_UNCOVERED: &[(&str, &str)] = &[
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

pub(super) fn validation_self_tests(path: &str) -> Option<&'static [&'static str]> {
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
pub(super) const LINKER_INPUT_EXTS: [&str; 4] = [".map", ".ld", ".lds", ".version"];

/// AFFECTED-PACKAGING-LD: a linker input of a crate's link (the products' scripts and lists): one of
/// [`LINKER_INPUT_EXTS`] under `crates/`. The same extensions elsewhere belong to their directory's rule: the
/// packages' `libc.so`/`libm.so` scripts `tools/deb/<flavour>/*.ld` are the packaging checks' (`TOOL_REACH`), a
/// conformance helper's version script `conformance/c/helpers/*.map` every conformance program's (rule 3), a file
/// under `csys/` is csys's; an unknown directory stays FULL as any unknown path.
pub(super) fn crate_linker_input(path: &str) -> bool {
    path.starts_with("crates/") && LINKER_INPUT_EXTS.iter().any(|e| path.ends_with(e))
}

/// Build configuration: a package's build script, a manifest or lock file, the toolchain file, clippy's or cargo's
/// configuration. AFFECTED-PACKAGING-LD: a build script is cargo's `build.rs` at a package root (`crates/<c>/build.rs`,
/// `xtask/build.rs`); a `build.rs` under a target directory (`src/`, `tests/`, `examples/`, `benches/`), such as
/// niji-locale's `src/build.rs` module, is a source file of that target.
pub(super) fn build_config(path: &str) -> bool {
    let file = path.rsplit('/').next().unwrap_or(path);
    let script = file == "build.rs" && !path.split('/').any(|c| matches!(c, "src" | "tests" | "examples" | "benches"));
    script || file == "Cargo.toml" || file == "Cargo.lock" || file.starts_with("rust-toolchain") || file == "clippy.toml" || path.starts_with(".cargo/")
}

pub(super) fn classify(path: &str) -> Option<Class> {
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
    if xtask_module(path) == Some("affected") {
        return Some(Class::XtaskOwn);
    }
    if let Some((_, cmds)) = XTASK_AUDITS.iter().find(|(m, _)| in_xtask_file(m, path)) {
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
    if let Some(s) = xtask_step(path).filter(|_| path.ends_with(".rs")) {
        return Some(Class::XtaskStep(s));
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

/// XTASK-AFFECTED-XTASK-TESTS (D-X.41): does the change to xtask source `f` stay inside its test module? A file that
/// is a test module (`test_module_file`) is all test code; otherwise needs the base diff (`Repo::xtask_diff`) and the
/// file's current text; anything missing is "no" (FULL).
pub(super) fn xtask_test_only(repo: &Repo, f: &str) -> bool {
    if !(f.starts_with("xtask/src/") && f.ends_with(".rs")) {
        return false;
    }
    if test_module_file(&repo.xtask_texts, f) {
        return true;
    }
    let Some(diff) = repo.xtask_diff.as_deref() else { return false };
    let Some((_, text)) = repo.xtask_texts.iter().find(|(p, _)| p == f) else { return false };
    test_module_change(diff, f, text)
}

/// Is `f` (`<dir>/<m>.rs`) an out-of-line test module: its parent `<dir>.rs` declares it only as a column-0
/// `#[cfg(test)]` line directly above a column-0 `mod <m>;` line? Its whole text then compiles only for tests. Any
/// other line declaring `mod <m>;` (a lookalike in a string, a second declaration) is "no".
pub(super) fn test_module_file(texts: &[(String, String)], f: &str) -> bool {
    let Some((dir, m)) = f.strip_suffix(".rs").and_then(|s| s.rsplit_once('/')) else { return false };
    let parent = format!("{dir}.rs");
    let Some((_, text)) = texts.iter().find(|(p, _)| *p == parent) else { return false };
    let decl = format!("mod {m};");
    let lines: Vec<&str> = text.lines().collect();
    let mut decls = (0..lines.len()).filter(|&i| lines[i].trim_end().ends_with(&decl)).peekable();
    decls.peek().is_some() && decls.all(|i| i > 0 && lines[i] == decl && lines[i - 1] == "#[cfg(test)]")
}

/// The 1-based line range strictly inside the file's test module: a column-0 `#[cfg(test)]` line, then a column-0
/// `mod <name> {` line, up to the first column-0 `}` line, after which only blank lines may follow (the module ends
/// the file, so a lookalike inside a string literal of the code above is never taken for it). `None`: no such module.
pub(super) fn test_module_interior(text: &str) -> Option<(usize, usize)> {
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
pub(super) fn test_module_change(diff: &str, file: &str, text: &str) -> bool {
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
pub(super) enum EntryLine<'a> {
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

pub(super) fn is_ident(s: &str) -> bool {
    s.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_') && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// A member type of an entry table: a type name, or `[<type>; <decimal digits>]`. A length that is a constant or an
/// expression (`[u8; N]`, `[u8; 4 + 4]`) is not one: other code can define or share it.
pub(super) fn entry_type(s: &str) -> bool {
    match s.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
        Some(inner) => inner.rsplit_once("; ").is_some_and(|(t, n)| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) && entry_type(t)),
        None => is_ident(s),
    }
}

pub(super) fn entry_line(l: &str) -> EntryLine<'_> {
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
pub(super) fn entry_of_lines(lines: &[&str]) -> Vec<Option<String>> {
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
pub(super) fn entry_change(diff: &str, file: &str, text: &str) -> Option<BTreeSet<String>> {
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
