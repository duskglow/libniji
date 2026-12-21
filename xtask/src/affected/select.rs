//! The selection: what a set of changed paths runs (steps, test targets, prechecks) per tier.

use super::*;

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
    /// Run `header_check.py` (C/C++ header compilation) when `headers/` or `libc-include/` changed.
    pub header_check: bool,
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
pub(super) fn run_prechecks_or_stop(root: &Path, log: &Path, sel: &Selection) -> Result<(), String> {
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
pub(super) fn run_gen_prechecks(root: &Path, log: &Path, sel: &Selection) -> Vec<&'static str> {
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
    pub(super) fn parse(s: &str) -> Result<Tier, String> {
        match s {
            "direct" => Ok(Tier::Direct),
            "wide" => Ok(Tier::Wide),
            "full" => Ok(Tier::Full),
            _ => Err(format!("--tier: `{s}` is not direct, wide or full")),
        }
    }
}

pub(super) fn add<K: Ord>(m: &mut BTreeMap<K, String>, k: K, why: &str) {
    m.entry(k).or_insert_with(|| why.to_string());
}

impl Selection {
    pub(super) fn wide(&mut self, repo: &Repo, krate: &str, why: &str) {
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
    pub(super) fn own_suite(&mut self, repo: &Repo, f: &str) {
        let Some(c) = repo.crate_of(f) else { return };
        if f[c.dir.len() + 1..].starts_with("src/") && f.ends_with(".rs") {
            add(&mut self.libs, c.name.clone(), &format!("{f}: the unit tests of the crate that owns the file"));
        }
    }

    /// Whatever else `f` selects: the tests of the product it is built into. `libc.a`: the layout and image-wide
    /// tests (a change can move start-up pages). `ld.so` only: no layout tests, but the image-wide tests (the loader
    /// makes every dynamic program's first system calls) and the niji-ld tests that run the built `ld.so`.
    pub(super) fn product_tests(&mut self, repo: &Repo, f: &str) {
        if repo.reaches_image(f) {
            self.layout_tests(repo, f);
        } else if repo.loader_only(f) {
            self.image_wide_tests(repo, &format!("{f}: linked into ld.so, whose system calls start every dynamic program under a server's profile"));
            for t in repo.targets.iter().filter(|t| t.krate == LDSO_TEST_CRATE && t.products) {
                add(&mut self.tests, (t.krate.clone(), t.name.clone()), &format!("{f}: built only into ld.so, which the test runs from the products"));
            }
        }
    }

    /// XTASK-AFFECTED-LAYOUT: the start-up layout tests ([`LAYOUT_TESTS`]) for a change that reaches `libc.a`.
    pub(super) fn layout_tests(&mut self, repo: &Repo, f: &str) {
        let why = format!("{f}: linked into libc.a, whose whole static image the start-up layout tests measure");
        for (k, t) in LAYOUT_TESTS {
            if repo.targets.iter().any(|x| x.krate == *k && x.name == *t) {
                add(&mut self.tests, (k.to_string(), t.to_string()), &why);
            }
        }
        self.image_wide_tests(repo, &format!("{f}: linked into libc.a, any of whose code can make a system call a server's profile refuses"));
    }

    /// The image-wide tests ([`IMAGE_WIDE_TESTS`]) for a change that reaches `libc.a` or `ld.so`.
    pub(super) fn image_wide_tests(&mut self, repo: &Repo, why: &str) {
        for (k, t) in IMAGE_WIDE_TESTS {
            if repo.targets.iter().any(|x| x.krate == *k && x.name == *t) {
                add(&mut self.tests, (k.to_string(), t.to_string()), why);
            }
        }
    }

    pub(super) fn all_conf(&mut self, repo: &Repo, why: &str) {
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
    pub(super) fn math_exports(&mut self, repo: &Repo, why: &str) {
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
    pub(super) fn math_coeffs(&mut self, repo: &Repo, f: &str) {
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
    pub(super) fn narrow(&mut self, repo: &Repo, krate: &str, name: &str, file: &str) {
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
    pub(super) fn narrow_direct(&mut self, repo: &Repo, krate: &str, name: &str, file: &str) {
        self.narrow_direct_by(repo, krate, name, file, None);
    }

    /// AFFECTED-LAYOUT-ROWS: the direct tier for a change to an entry table ([`ENTRY_TABLES`]) that changes only the
    /// `entries` ([`entry_change`]). As [`Selection::narrow_direct`], with the module's users narrowed to the modules
    /// whose text names a changed entry (as a whole word: through any import, alias of the module or glob), and the
    /// targets to those naming a changed entry or one of those users. A module that names the table's module but no
    /// changed entry cannot see the change: entries are plain `#[repr(C)]` types, and a type no code names changes no
    /// code. The table's own crate keeps its unit tests (and clippy).
    pub(super) fn narrow_entries(&mut self, repo: &Repo, krate: &str, name: &str, file: &str, entries: &BTreeSet<String>) {
        self.narrow_direct_by(repo, krate, name, file, Some(entries));
    }

    pub(super) fn narrow_direct_by(&mut self, repo: &Repo, krate: &str, name: &str, file: &str, only: Option<&BTreeSet<String>>) {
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
            // An area module of niji-products has no support directory of its own: it names the files by path.
            let has_support = |t: &Target| !t.support.is_empty() || t.krate == crate::products_area::PACKAGE;
            for t in repo.targets.iter().filter(|t| eligible.contains(&t.krate) && has_support(t)) {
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

/// Whether `text` names `word` as a whole identifier (not as part of a longer one).
pub(super) fn names_word(text: &str, word: &str) -> bool {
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

pub(super) fn select_with(repo: &Repo, files: &[String], products: bool, tier: Tier, train: bool) -> Selection {
    let mut sel = select_files(repo, files, products, tier);
    if train && !sel.full.is_empty() {
        sel.hand_to_train(repo, files);
    }
    sel
}

pub(super) fn select_files(repo: &Repo, files: &[String], products: bool, tier: Tier) -> Selection {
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
        if matches!(
            f,
            "crates/boundary/src/ffi.rs" | "crates/boundary/src/caller_alloc.rs" | "crates/boundary/src/arch/mod.rs"
        ) || f.starts_with("csys/include/")
            || f.starts_with("csys/src/machine/")
        {
            sel.k5 = true;
        }
        sel.gen_prechecks.extend(gen_prechecks_for(f).into_iter().map(String::from));
        // AFFECTED-COVERAGE: a test set no ordinary pass builds (a crate feature, the fuzz library) runs where it is
        // affected; the train runs every one (`cargo xtask test`, step `test-sets`).
        for r in crate::coverage::runs_for(f) {
            add(&mut sel.test_sets, r.id(), &format!("{f}: {}", r.why));
        }
        sel.product_tests(repo, f);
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
            Some(Class::XtaskStep) => {
                let what = sel.xtask_steps(repo, f, &format!("{f} changed"));
                sel.notes.push(format!("{f}: an xtask step module only its own steps run (XTASK_TRAIN leaf): {}, `cargo xtask static`; not FULL", what.join(", ")));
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
pub(super) fn ordinary_mapping(repo: &Repo, f: &str, sel: &mut Selection) {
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
    pub(super) fn of(f: &str) -> TrainClass {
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

/// One xtask module's gate steps ([`XTASK_TRAIN`]).
pub(super) struct XtaskRow {
    pub(super) module: &'static str,
    /// Its commands (`cargo xtask <c>`).
    pub(super) cmds: &'static [&'static str],
    /// Its cheap steps (precheck names, run first).
    pub(super) checks: &'static [&'static str],
    /// It shapes the start-up image: the start-up layout tests on fresh products.
    pub(super) startup: bool,
    /// Only its own steps run its code (the unit test `step_modules_reach_only_their_steps`): a change to it selects
    /// its steps in every tier but full ([`Class::XtaskStep`]). Otherwise it escalates and its steps are the per-fix
    /// tier's bounded set ([`Selection::bounded`]).
    pub(super) leaf: bool,
}

const fn row(module: &'static str, cmds: &'static [&'static str], checks: &'static [&'static str], startup: bool, leaf: bool) -> XtaskRow {
    XtaskRow { module, cmds, checks, startup, leaf }
}

/// The one table from an xtask module to the gate steps it implements (D-X.262). A module not listed gets the xtask
/// unit tests, clippy and `cargo xtask static` (which runs every source check) only. A leaf row is a generator the
/// product build does not call (its `--check` proves the committed output still follows from it; a changed output
/// is a changed file with its own mapping) or a step only its command runs; shared code (`main.rs`, the runners, the
/// product build and what it calls) is never a leaf. `xtask_train_rows_are_live` keeps every row reachable.
pub(super) const XTASK_TRAIN: &[XtaskRow] = &[
    row("so", &[LAYOUT_CHECK], &[], true, false),
    row("hottext", &[LAYOUT_CHECK], &[], true, false),
    row("coldbss", &[LAYOUT_CHECK], &[], true, false),
    row("layout", &[LAYOUT_CHECK], &[], true, false),
    row("layout_verdict", &[LAYOUT_CHECK], &[], true, false),
    row("startup_ro", &[LAYOUT_CHECK], &[], true, false),
    row("native_examples", &["native"], &[], false, false),
    row("rust_dylib", &["rust-dylib"], &[], false, true),
    row("spec", &[], &["stubs", "trace"], false, false),
    row("trace", &[], &["stubs", "trace"], false, true),
    row("csys", &[], &["csys-gen-check"], false, true),
    row("abi", &[], &["abi-gen-check", "headers-gen-check"], false, false),
    row("headers", &[], &["headers-gen-check"], false, false),
    row("unicode", &[], &["unicode-gen-check"], false, false),
    row("encodings", &[], &["encodings-gen-check"], false, true),
    row("encodings_cjk", &[], &["encodings-gen-check"], false, true),
    row("charmaps", &[], &["encodings-gen-check", "locale-gen-check"], false, false),
    row("langinfo", &[], &["locale-gen-check"], false, true),
    row("native", &[], &["native-gen-check"], false, false),
    row("compat", &[], &["compat-gen-check"], false, false),
    row("math", &[], &["math-gen-check", "remez-check", "tables-check"], false, false),
];

/// A workspace manifest: the top `Cargo.toml`, the product workspace's root [`PRODUCT_MANIFEST`] or a member's
/// `crates/<c>/Cargo.toml`, where the crate graph's edges are written. `fuzz/` is its own workspace.
pub(super) fn crate_graph_manifest(f: &str) -> bool {
    f == "Cargo.toml" || f == PRODUCT_MANIFEST || (f.starts_with("crates/") && f.ends_with("/Cargo.toml") && f.matches('/').count() == 2)
}

/// The product workspace's root manifest: its profiles (`fast`, `release`) build libc.a, libc.so.6 and ld.so.
pub(super) const PRODUCT_MANIFEST: &str = "crates/Cargo.toml";

/// The [`XTASK_TRAIN`] row of the xtask module `path` belongs to.
pub(super) fn xtask_row(path: &str) -> Option<&'static XtaskRow> {
    let m = xtask_module(path)?;
    XTASK_TRAIN.iter().find(|r| r.module == m)
}

impl Selection {
    /// XTASK-RECORD-READERS: the narrowed xtask tests run (record readers selected, the whole suite not).
    pub fn xtask_narrowed(&self) -> bool {
        !self.xtask_tests && (!self.xtask_readers.units.is_empty() || !self.xtask_readers.itests.is_empty())
    }

    /// Tests: no rule escalated (neither FULL nor, in a per-fix tier, the train's).
    #[cfg(test)]
    pub(super) fn no_escalation(&self) -> bool {
        self.full.is_empty() && self.train.is_empty()
    }

    /// GATE-DEV-NO-FULL: move every escalation to [`Selection::train`] and select, per changed file it names, the
    /// bounded set of the file's [`TrainClass`]. A bounded mapping that escalates again (the own mapping of a generated
    /// source) adds a train line, never FULL.
    pub(super) fn hand_to_train(&mut self, repo: &Repo, files: &[String]) {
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

    /// The xtask set of changed xtask file `f`: the xtask unit tests, the xtask clippy, `cargo xtask static` and its
    /// module's [`XTASK_TRAIN`] row (commands, cheap steps, the start-up layout tests). Returns what it selected.
    pub(super) fn xtask_steps(&mut self, repo: &Repo, f: &str, why: &str) -> Vec<String> {
        self.xtask_tests = true;
        add(&mut self.clippy, "xtask".to_string(), why);
        self.xtask_cmds.insert("static".to_string());
        let mut what = vec!["the xtask unit tests, clippy".to_string()];
        let Some(r) = xtask_row(f) else { return what };
        for c in r.cmds {
            self.xtask_cmds.insert(c.to_string());
            self.example_steps |= matches!(*c, "native" | "rust-dylib");
            what.push(format!("`cargo xtask {c}`"));
        }
        for c in r.checks {
            self.gen_prechecks.insert(c.to_string());
            what.push(format!("precheck `{c}`"));
        }
        if r.startup {
            self.layout_tests(repo, f);
            what.push("the start-up layout tests".into());
        }
        what
    }

    /// The bounded set of changed file `f` (`""`: a reason that names no changed file, as an unknown path).
    pub(super) fn bounded(&mut self, repo: &Repo, f: &str) {
        let class = if f.is_empty() { TrainClass::Unknown } else { TrainClass::of(f) };
        let why = format!("{f}: bounded set ({class:?}); FULL is the train's");
        self.xtask_cmds.insert("static".to_string());
        let mut what: Vec<String> = Vec::new();
        match class {
            TrainClass::Xtask => what.extend(self.xtask_steps(repo, f, &why)),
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
                if f.starts_with("headers/") || f.starts_with("libc-include/") {
                    self.header_check = true;
                    what.push("C/C++ header compilation (header_check.py)".into());
                }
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
                if crate_graph_manifest(f) {
                    // The crate graph's edges live in the manifests (what the Rust dylib compiles). libc.a's layout
                    // moves with the product workspace's profiles and with a manifest of a crate it links; the top
                    // manifest selects the layout too (its workspace tables reach the members).
                    self.xtask_cmds.insert("rust-dylib".to_string());
                    self.example_steps = true;
                    what.push("`cargo xtask rust-dylib` (a manifest: the crate graph)".into());
                    if f == "Cargo.toml" || f == PRODUCT_MANIFEST || repo.reaches_image(f) {
                        self.xtask_cmds.insert(LAYOUT_CHECK.to_string());
                        self.layout_tests(repo, f);
                        what.push("`cargo xtask layout-check` and the start-up layout tests (libc.a's profiles and crates)".into());
                    }
                }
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
