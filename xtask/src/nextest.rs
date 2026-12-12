//! The test runner of `cargo xtask test` and `cargo xtask affected --run`: cargo-nextest when it
//! is installed and `NIJI_NO_NEXTEST` is unset, else `cargo test` exactly as before.
//!
//! Why: `cargo test` runs the test binaries one after another, and most integration binaries
//! hold one or two long tests, so a gate used one or two of a machine's cores. nextest runs every
//! test as a process of its own, across binaries, under `.config/nextest.toml` (the serial test
//! groups and why, no retries). nextest does not run doctests: the caller runs `cargo test --doc`.
//!
//! nextest's own report is passed through unchanged; at the end this adds the lines the summary
//! tools read from a `cargo test` log (`~/bin/test-summary`, `affected`'s summary): one
//! `test result: ...` line with the run's counts and a `---- <binary> <test> stdout ----` line per
//! failed test.

use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

/// Integration targets `(crate, target)` that run in the first pass only, not again with the
/// exports interposed (#889, GATE-MATH-SHARD-3): niji-math's pure-Rust accuracy sweeps. They
/// call libniji's Rust functions directly against the Rust test oracle, export no C symbol, call
/// no C-family function and build or run no C program, so the interposed exports change nothing
/// they check, while the second run doubled the longest part of the gate. A target that calls
/// C-family code or runs a C program against the products stays in both passes
/// (`pass0_only_targets_are_pure_rust` guards the list with `pass0_violations`).
pub const PASS0_ONLY: &[(&str, &str)] = &[("niji-math", "special_cr"), ("niji-math", "mp_kernels")];

/// The `#[path]` includes a `PASS0_ONLY` target may have (paths as written, relative to the
/// target's directory): support modules that run no program and touch no C code. An include is
/// opaque to a scan of the target alone, so [`pass0_violations`] scans each listed file with the
/// same rules and refuses any other include. `verdict.rs` is the sweep verdict cache (D-10.57);
/// its program inputs are in `verdict_programs.rs`, which is deliberately not listed.
#[cfg(test)]
pub const PASS0_INCLUDES: &[&str] = &["../../core/tests/support/verdict.rs"];

/// What a `PASS0_ONLY` target and its includes may not use: each builds or runs a C program or
/// reaches C-family code, which the interposed exports would change.
#[cfg(test)]
const PASS0_BANNED: &[&str] = &["Command", "extern \"C\"", "niji_boundary", "oracle.rs", "dlsym", "libc::"];

/// Why the source `src` of a `PASS0_ONLY` target cannot run in the first pass only (empty: it
/// can): every banned use in the target or in a file it includes, every `#[path]` include not in
/// [`PASS0_INCLUDES`], a listed include that `read` cannot read, and an include in an included
/// file. `read` gets the include's path as written.
#[cfg(test)]
pub fn pass0_violations(src: &str, read: &dyn Fn(&str) -> Option<String>) -> Vec<String> {
    fn banned(text: &str, what: &str, why: &mut Vec<String>) {
        why.extend(PASS0_BANNED.iter().filter(|b| text.contains(*b)).map(|b| format!("{what} uses `{b}`")));
    }
    fn includes(text: &str) -> impl Iterator<Item = &str> {
        text.lines().map(str::trim_start).filter(|l| l.starts_with("#[path")).map(|l| l.split('"').nth(1).unwrap_or(l))
    }
    let mut why = Vec::new();
    banned(src, "the target", &mut why);
    for inc in includes(src) {
        if !PASS0_INCLUDES.contains(&inc) {
            why.push(format!("the target includes `{inc}`, which is not in PASS0_INCLUDES"));
            continue;
        }
        let Some(text) = read(inc) else {
            why.push(format!("the include `{inc}` cannot be read"));
            continue;
        };
        banned(&text, inc, &mut why);
        why.extend(includes(&text).map(|i| format!("the include `{inc}` includes `{i}`")));
    }
    why
}

/// Whether `(krate, target)` is in `PASS0_ONLY`.
pub fn pass0_only(krate: &str, target: &str) -> bool {
    PASS0_ONLY.iter().any(|&(c, t)| c == krate && t == target)
}

/// The name ending of a products module: its tests build C programs against the products
/// (`target/niji/libc.a`) and against the host library, run each as a child and compare them.
/// The tree checks hold each module of `products_area::AREAS` to it.
#[cfg(test)]
pub const PRODUCTS_SUFFIX: &str = "_products";

/// Products targets `(crate, target)` that also run in the second pass (PASS2-PRODUCTS-ONCE,
/// D-X.161; it supersedes D-X.36's shard-0 rule). Every other products module of an area binary
/// runs in the first pass only: its subject is the child programs, which the second pass does not change (it
/// rewrites the harness's interpreter and sets only `MALLOC_PERTURB_`, D-X.137, which most harnesses
/// clear from the children's environment), so a second run compares the same programs' output again
/// and adds only the harness's own spawn and pipe reads on libniji, which every other second-pass
/// test that starts a child also makes. Listed: the targets that have failed in the second pass
/// only (TEST-REDUNDANCY-AUDIT H1: 608 CI gates and 90 developer gates since 2026-10-21).
pub const PASS2_PRODUCTS: &[(&str, &str)] = &[(crate::products_area::PACKAGE, "heap_meta_products"), (crate::products_area::PACKAGE, "hot_text_products"), (crate::products_area::PACKAGE, "timers_products")];

/// Whether test target `target` of `krate` is a products target that runs in the first pass only
/// (D-X.161): a module of a products area binary (`products_area::AREAS`) not in
/// [`PASS2_PRODUCTS`]. A new module runs once unless it is listed there. A `*_products` target
/// outside the area binaries runs in both passes, as [`products_once_term`] leaves it in.
pub fn products_once(krate: &str, target: &str) -> bool {
    crate::products_area::locate(krate, target).module.is_some() && !PASS2_PRODUCTS.contains(&(krate, target))
}

/// Whether test target `target` of `krate` runs in the first pass only: a pure-Rust sweep
/// ([`PASS0_ONLY`]) or a products target not kept for the second pass ([`products_once`]).
pub fn first_pass_only(krate: &str, target: &str) -> bool {
    pass0_only(krate, target) || products_once(krate, target)
}

/// A sharded test family of which the second pass runs the first shard only (D-X.167):
/// `(crate, target, family, first shard, later shards)`; a test's name is the family then the shard.
pub type ShardFamily = (&'static str, &'static str, &'static str, &'static str, &'static [&'static str]);

/// strstr_find's later needle-length shards (`M_SHARDS` there: 0..16 is the first).
const STRSTR_LATER: &[&str] = &["m_16_to_31", "m_32_to_47", "m_48_to_70"];

/// Sharded families of niji-boundary kernel sweeps that run every shard in the first pass and only
/// the first in the second (PASS2-KERNEL-SHARD0, TEST-REDUNDANCY-AUDIT M1, D-X.167). The tests call
/// niji-boundary's Rust functions in the test binary itself, the same code in both passes; what the
/// second pass changes for that code is the thread block, the heap and the locale reached through
/// the thread block, and a shard (a needle-length or size range) varies none of them, so the first
/// shard meets them as every later one would. A shard added later runs in both passes until listed.
pub const PASS2_SHARD0: &[ShardFamily] = &[
    ("niji-boundary", "strstr_find", "strstr_matches_a_naive_search_at_every_length_position_and_alignment::", "m_0_to_15", STRSTR_LATER),
    ("niji-boundary", "strstr_find", "strcasestr_matches_a_naive_search_in_the_c_locale::", "m_0_to_15", STRSTR_LATER),
    ("niji-boundary", "strstr_find", "strcasestr_matches_a_naive_search_in_a_utf8_locale::", "m_0_to_15", STRSTR_LATER),
    ("niji-boundary", "small_compare", "compares_match_a_byte_loop_at_every_size_alignment_and_difference_in_each_build_", "0", &["1", "2", "3", "4"]),
];

/// The filterset term of the later shards of the [`PASS2_SHARD0`] families whose `(crate,
/// target)` `keep` accepts, one `binary_id(..) & (test(=..) | ..)` group per target in list order;
/// `None` when it accepts none.
fn later_shards_term(keep: impl Fn(&str, &str) -> bool) -> Option<String> {
    let mut groups: Vec<(String, Vec<String>)> = Vec::new();
    for &(c, t, family, _, later) in PASS2_SHARD0.iter().filter(|f| keep(f.0, f.1)) {
        let id = format!("{c}::{t}");
        let tests = later.iter().map(|s| format!("test(={family}{s})"));
        match groups.iter_mut().find(|(b, _)| *b == id) {
            Some((_, v)) => v.extend(tests),
            None => groups.push((id, tests.collect())),
        }
    }
    let terms: Vec<String> = groups.iter().map(|(b, v)| format!("(binary_id({b}) & ({}))", v.join(" | "))).collect();
    (!terms.is_empty()).then(|| terms.join(" | "))
}

/// The filterset term of the products-table tests (D-X.259), which run in the first pass only: every
/// test, in any binary, whose name ends in `products_table::MARK`. They read only the products'
/// symbol tables and versions.tsv, which the second pass does not change (`products-table` holds the
/// name to the body). A name pattern matching no test is no error, unlike a `binary_id` one.
pub fn products_table_term() -> String {
    format!("test(/{}$/)", crate::products_table::MARK)
}

/// The nextest arguments of a second (native) pass over crate `krate`'s targets `targets`
/// (`affected`'s native pass): they leave out the products-table tests and the later
/// [`PASS2_SHARD0`] shards of those targets.
pub fn pass2_filter(krate: &str, targets: &[&str]) -> Vec<String> {
    let terms: Vec<String> = std::iter::once(products_table_term()).chain(later_shards_term(|c, t| c == krate && targets.contains(&t))).collect();
    vec!["-E".to_string(), format!("not ({})", terms.join(" | "))]
}

/// The features of the exports-interposed suite (D-4.13): libniji's C symbols defined in the test
/// binary itself, so a process the host started runs libniji's heap and string functions on the
/// foreign path, and the test builds' `#[cfg(feature = "export")]` code is compiled in.
pub const INTERPOSED_FEATURES: &str = "niji-boundary/export,niji-boundary/selftest";

/// The test targets of the interposed suite (ruling #6820; PASS2-NATIVE-POISON, D-X.137): those that
/// reach code the `export` feature compiles differently, or whose subject is the foreign path. Every
/// other target runs natively only (the second pass, `pass2.rs`), where its C-family blocks come from
/// the products' heap, poisoned as the test binary's own heap is here (`pass2::products_perturb`).
/// Kept: the source checks `feature = "export"` (`heap_threads`, `s29_rpc_clnt_svc_stubs`; a unit
/// test of this file holds every such target here); it calls `reallocarray`, which goes by symbol
/// only with `export` (`caller_alloc::reallocarray`), or `mcheck`, which meets the heap's `VIRGIN`
/// bit only there (`s03_memory_symbols`, `s03_memory_clauses`, `native_v1`); the foreign path itself
/// (`heap_threads`, `tb_foreign_*`, `heap_foreign_pair_cost`); and `pass2_native_process`, which
/// checks each pass's own process. handoff/PASS2-NATIVE-POISON.md has the table of every target.
pub const INTERPOSED: &[(&str, &str)] = &[
    ("niji-boundary", "heap_foreign_pair_cost"),
    ("niji-boundary", "heap_threads"),
    ("niji-boundary", "native_v1"),
    ("niji-boundary", "pass2_native_process"),
    ("niji-boundary", "s03_memory_symbols"),
    ("niji-boundary", "s29_rpc_clnt_svc_stubs"),
    ("niji-boundary", "tb_foreign_low_words"),
    ("niji-boundary", "tb_foreign_words"),
    ("niji", "s03_memory_clauses"),
];

/// Whether test target `target` of `krate` (`""`: the unit tests) runs again with the exports
/// interposed (ruling #6820): niji-boundary's unit tests (the library's own `cfg(feature = "export")`
/// code) and the targets in [`INTERPOSED`]. A new target runs natively only unless it is listed there.
pub fn interposed(krate: &str, target: &str) -> bool {
    (krate == "niji-boundary" && target.is_empty()) || INTERPOSED.contains(&(krate, target))
}

/// The package directories of the interposed suite's packages.
const SUITE_DIRS: &[(&str, &str)] = &[("niji-boundary", "crates/boundary"), ("niji", "crates/core")];

/// The cargo selections of the interposed suite, one per package: `-p <package>`, `--lib` when its
/// unit tests belong to it, then `--test <t>` for each of its test targets (`tests/*.rs`) that does.
pub fn interposed_runs(root: &std::path::Path) -> Result<Vec<Vec<String>>, String> {
    let mut runs = Vec::new();
    for (krate, dir) in SUITE_DIRS {
        let tests = root.join(dir).join("tests");
        let mut ts: Vec<String> = std::fs::read_dir(&tests)
            .map_err(|e| format!("{}: {e}", tests.display()))?
            .flatten()
            .filter_map(|e| e.file_name().to_str().and_then(|n| n.strip_suffix(".rs")).map(str::to_string))
            .filter(|t| interposed(krate, t))
            .collect();
        ts.sort();
        let mut args = vec!["-p".to_string(), krate.to_string()];
        if interposed(krate, "") {
            args.push("--lib".into());
        }
        for t in ts {
            args.extend(["--test".to_string(), t]);
        }
        runs.push(args);
    }
    Ok(runs)
}

/// The filterset term of the products modules that run in the first pass only (D-X.161): every
/// test of the area binaries (`products_area::AREAS`, each by its binary id) but those of
/// [`PASS2_PRODUCTS`]. Only binaries by name: nextest refuses a filterset whose `binary_id` term
/// matches no binary, which a pattern can do unseen (`filter_terms_name_binaries` checks the names).
fn products_once_term() -> String {
    let areas: Vec<String> = crate::products_area::AREAS.iter().map(|(a, _)| format!("binary_id({}::{a})", crate::products_area::PACKAGE)).collect();
    let kept: Vec<String> = PASS2_PRODUCTS.iter().map(|(c, t)| crate::products_area::nextest_term(c, t)).collect();
    format!("(({}) & not ({}))", areas.join(" | "), kept.join(" | "))
}

/// The nextest filter of the second pass: every test but those of the targets that run in the
/// first pass only (`PASS0_ONLY`, the products targets of [`products_once`]) and the later shards
/// of the [`PASS2_SHARD0`] families.
/// `None` when `extra` brings its own filter expression (nextest ORs several `-E`s, so adding one
/// would widen the caller's selection): the pass then runs as the caller asked.
/// `once` adds the binary ids `unchanged_binaries` found (CI-GATE-DIET); one already left out by
/// the rules above is not repeated.
pub fn pass1_filter(extra: &[String], once: &[String]) -> Option<Vec<String>> {
    if extra.iter().any(|a| a == "-E" || a.starts_with("--filter") || a.starts_with("-E")) {
        return None;
    }
    let mut ids: Vec<String> = PASS0_ONLY.iter().map(|(c, t)| format!("binary_id({c}::{t})")).collect();
    ids.push(products_once_term());
    ids.push(products_table_term());
    ids.extend(later_shards_term(|_, _| true));
    ids.extend(once.iter().filter(|b| !b.split_once("::").is_some_and(|(c, t)| first_pass_only(c, t))).map(|b| format!("binary_id({b})")));
    Some(vec!["-E".to_string(), format!("not ({})", ids.join(" | "))])
}

/// The marker of niji-boundary's code in a test binary: its crate name, which every symbol
/// (legacy and v0 mangling) and debug-info unit of that crate's code carries.
const BOUNDARY_MARK: &[u8] = b"niji_boundary";

/// Whether a binary's bytes may hold niji-boundary code. The exports-interposed pass changes
/// only niji-boundary's features (`export = []` enables nothing in any other crate), and rustc
/// links a dependency only into binaries that use it, so a binary without the marker is the same
/// code in both passes and runs once (CI-GATE-DIET). Unreadable or empty = may hold it.
pub fn may_hold_boundary_code(bytes: Option<&[u8]>) -> bool {
    match bytes {
        Some(b) if !b.is_empty() => b.windows(BOUNDARY_MARK.len()).any(|w| w == BOUNDARY_MARK),
        _ => true,
    }
}

/// `(binary id, binary path, package id)` of every test binary in `cargo nextest list
/// --list-type binaries-only --message-format json` output (package id empty when absent).
fn listed_binaries(json: &str) -> Vec<(String, String, String)> {
    let field = |chunk: &str, key: &str| chunk.split_once(key).and_then(|(_, r)| r.split_once('"')).map(|(v, _)| v.to_string());
    json.split("\"binary-id\":\"").skip(1).filter_map(|c| Some((c.split_once('"')?.0.to_string(), field(c, "\"binary-path\":\"")?, field(c, "\"package-id\":\"").unwrap_or_default()))).collect()
}

/// The package graph of `cargo metadata --format-version 1` (its `resolve` section), every kind
/// of dependency (normal, build and dev: a test binary links its package's dev-dependencies).
#[derive(Debug, Default)]
struct PackageGraph {
    /// package id -> `(id, dev_only)` of each package it depends on; `dev_only` when every kind of
    /// that dependency is `dev` (linked only into the package's own tests, examples and benches).
    deps: std::collections::BTreeMap<String, Vec<(String, bool)>>,
    /// niji-boundary's package id.
    boundary: String,
}

impl PackageGraph {
    /// The graph of a `cargo metadata --format-version 1` output; `None` when it has no resolve
    /// graph or no niji-boundary package (then nothing is proven independent).
    fn parse(json: &str) -> Option<PackageGraph> {
        let (packages, resolve) = json.split_once("\"resolve\":{")?;
        // A package object opens with its name and version, then its id (a dependency entry
        // names the package but carries no version); the id itself names the package.
        let after = packages.split_once("{\"name\":\"niji-boundary\",\"version\":\"")?.1;
        let boundary = after.split_once("\"id\":\"")?.1.split_once('"')?.0.to_string();
        if !boundary.contains("niji-boundary") {
            return None;
        }
        let mut deps = std::collections::BTreeMap::new();
        for node in resolve.split("{\"id\":\"").skip(1) {
            let (id, rest) = node.split_once('"')?;
            let list = rest.split_once("\"dependencies\":[")?.1.split_once(']')?.0;
            let dev = dev_only_deps(rest);
            deps.insert(id.to_string(), list.split(',').map(|d| d.trim().trim_matches('"').to_string()).filter(|d| !d.is_empty()).map(|d| { let only = dev.contains(&d); (d, only) }).collect());
        }
        (deps.contains_key(&boundary)).then_some(PackageGraph { deps, boundary })
    }

    /// Whether a test binary of `pkg` can link niji-boundary: `pkg` is niji-boundary or depends on
    /// it, directly or through other packages. Every dependency of `pkg` itself counts (its test
    /// binaries link its dev-dependencies); further down, a dev-only dependency does not, since
    /// cargo links a package's dev-dependencies only into that package's own tests, examples and
    /// benches (GATE-TEST-TIME: niji-rt's dev-dependency on niji-boundary made xtask, which uses
    /// niji-rt through niji-ld, run its 500 unit tests in both passes). A package the graph does
    /// not hold may depend on it.
    fn reaches_boundary(&self, pkg: &str) -> bool {
        let mut seen = std::collections::BTreeSet::new();
        let mut todo = vec![(pkg.to_string(), true)];
        while let Some((p, top)) = todo.pop() {
            if p == self.boundary {
                return true;
            }
            let Some(ds) = self.deps.get(&p) else { return true };
            if seen.insert((p, top)) {
                todo.extend(ds.iter().filter(|(_, dev_only)| top || !dev_only).map(|(d, _)| (d.clone(), false)));
            }
        }
        false
    }
}

/// The ids of a resolve node's dependencies whose every kind is `dev`, from the node's text after
/// its id (its `deps` entries in cargo's layout: `{"name":..,"pkg":"<id>","dep_kinds":[{"kind":
/// "dev"|"build"|null,..},..]}`). A node without `deps`, or an entry that names any other kind or
/// no kind, gives nothing: such a dependency counts as linked.
fn dev_only_deps(node: &str) -> std::collections::BTreeSet<String> {
    let Some((_, deps)) = node.split_once("\"deps\":[") else { return Default::default() };
    deps.split("\"pkg\":\"")
        .skip(1)
        .filter_map(|entry| {
            let (id, kinds) = entry.split_once('"')?;
            let dev_only = kinds.contains("\"kind\":\"dev\"") && !kinds.contains("\"kind\":null") && !kinds.contains("\"kind\":\"build\"");
            dev_only.then(|| id.to_string())
        })
        .collect()
}

/// Why a test binary runs in the first pass only, or `None` when it runs in both. A binary whose
/// package does not depend on niji-boundary cannot link it (TVA-XTASK-RUN-ONCE); else the
/// binary itself must not hold the marker (CI-GATE-DIET). No graph = the byte rule alone.
fn run_once_reason(package: &str, graph: Option<&PackageGraph>, bytes: impl FnOnce() -> Option<Vec<u8>>) -> Option<&'static str> {
    let independent = match graph {
        Some(g) => !package.is_empty() && !g.reaches_boundary(package),
        None => false,
    };
    if independent {
        Some("no dependency on niji-boundary")
    } else if !may_hold_boundary_code(bytes().as_deref()) {
        Some("no `niji_boundary` in the binary")
    } else {
        None
    }
}

/// The package graph of the workspace with `features`, or `None` (printed) when cargo cannot give it.
fn package_graph(cargo: &str, root: &std::path::Path, features: &[String]) -> Option<PackageGraph> {
    let out = poison(&mut Command::new(cargo)).current_dir(root).args(["metadata", "--format-version", "1", "--offline"]).args(features).stderr(Stdio::inherit()).output();
    let graph = out.ok().filter(|o| o.status.success()).and_then(|o| PackageGraph::parse(&String::from_utf8_lossy(&o.stdout)));
    if graph.is_none() {
        eprintln!("second pass:no package graph from `cargo metadata`; only the binaries' bytes decide");
    }
    graph
}

/// The test binaries of the exports-interposed build (`features`) that cannot hold niji-boundary
/// code, printed with the reason. Any failure to list = none (every binary runs in both passes).
pub fn unchanged_binaries(cargo: &str, root: &std::path::Path, features: &[String]) -> Vec<String> {
    let out = poison(&mut Command::new(cargo)).current_dir(root).args(["nextest", "list", "--workspace"]).args(features).args(["--list-type", "binaries-only", "--message-format", "json"]).stderr(Stdio::inherit()).output();
    let Ok(out) = out.map_err(|e| eprintln!("second pass:cannot list the binaries ({e}); all run")) else { return Vec::new() };
    if !out.status.success() {
        eprintln!("second pass:listing the binaries failed ({}); all run", out.status);
        return Vec::new();
    }
    let graph = package_graph(cargo, root, features);
    let mut once: Vec<(String, &str)> = listed_binaries(&String::from_utf8_lossy(&out.stdout)).into_iter().filter_map(|(id, path, pkg)| Some((id, run_once_reason(&pkg, graph.as_ref(), || std::fs::read(&path).ok())?))).collect();
    once.sort();
    eprintln!("second pass: {} test binaries hold no niji-boundary code; they ran in the first pass and do not run again:", once.len());
    for (b, why) in &once {
        eprintln!("  once: {b} ({why})");
    }
    once.into_iter().map(|(b, _)| b).collect()
}

/// Whether the workspace tests run under nextest: installed, and not switched off.
pub fn available(cargo: &str) -> bool {
    if std::env::var_os("NIJI_NO_NEXTEST").is_some() {
        return false;
    }
    Command::new(cargo).args(["nextest", "--version"]).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
}

/// What the summary lines need from nextest's report (its stderr).
#[derive(Default, Debug, PartialEq)]
struct Tally {
    passed: u64,
    failed: u64,
    skipped: u64,
    seconds: String,
    summary: bool,
    failures: Vec<String>,
}

/// A status nextest reports for a test that did not pass: FAIL, TIMEOUT, ABORT, SIGSEGV, ...
pub(crate) fn failing_status(s: &str) -> bool {
    matches!(s, "FAIL" | "TIMEOUT" | "ABORT" | "LEAK-FAIL" | "EXECFAIL") || (s.starts_with("SIG") && s.len() > 3 && s[3..].bytes().all(|b| b.is_ascii_uppercase()))
}

impl Tally {
    fn line(&mut self, l: &str) {
        let t = l.trim_start();
        let Some((status, rest)) = t.split_once(' ') else { return };
        let rest = rest.trim_start();
        // "<STATUS> [ 1.234s] (12/345) <binary> <test>"; the counter is absent in some versions.
        let Some(after) = rest.strip_prefix('[').and_then(|r| r.split_once(']')).map(|(d, r)| (d.trim(), r.trim_start())) else { return };
        let (duration, mut rest) = after;
        if status == "Summary" {
            self.summary = true;
            self.seconds = duration.to_string();
            // "345 tests run: 340 passed, 2 failed, 1 timed out, 4 skipped"
            let w: Vec<&str> = rest.split([' ', ',', ':']).filter(|s| !s.is_empty()).collect();
            for i in 1..w.len() {
                let n: u64 = w[i - 1].parse().unwrap_or(0);
                match w[i] {
                    "passed" => self.passed += n,
                    "failed" | "timed" => self.failed += n,
                    "skipped" => self.skipped += n,
                    _ => {}
                }
            }
            return;
        }
        if !failing_status(status) {
            return;
        }
        if rest.starts_with('(') {
            rest = rest.split_once(')').map_or("", |(_, r)| r.trim_start());
        }
        let name = rest.trim_end().to_string();
        if !name.is_empty() && !self.failures.contains(&name) {
            self.failures.push(name);
        }
    }

    /// The lines of a `cargo test` log the summary tools read.
    fn report(&self, ok: bool) -> String {
        let mut out = String::new();
        for f in &self.failures {
            out.push_str(&format!("---- {f} stdout ----\n"));
        }
        let verdict = if ok && self.failed == 0 && self.failures.is_empty() && self.summary { "ok" } else { "FAILED" };
        out.push_str(&format!(
            "test result: {verdict}. {} passed; {} failed; {} ignored; 0 measured; 0 filtered out; finished in {} (nextest{})\n",
            self.passed,
            self.failed.max(self.failures.len() as u64),
            self.skipped,
            if self.seconds.is_empty() { "?" } else { &self.seconds },
            if self.summary { "" } else { ": no summary line - the run did not finish" }
        ));
        out
    }
}

/// The test processes poison the blocks they free (FREE-POISON-TESTS): the test builds of
/// `niji-boundary` take this variable as `M_PERTURB` (`heap::TEST_PERTURB`), so a read after
/// `free` sees 0xa5 bytes on every host, every run (a block of the C family: in the exports-interposed
/// pass, where libniji's heap serves it, and in the native pass, whose runner hands the byte to the
/// products' heap as `MALLOC_PERTURB_`, `pass2::products_perturb`; perturbation also holds such blocks back a while). Set on test commands only, never on benches
/// or timing runs; its own name, so the host's `malloc` (cargo, rustc) is not perturbed.
pub const POISON: (&str, &str) = ("NIJI_TEST_MALLOC_PERTURB", "165");

/// `cmd` with [`POISON`] in its environment.
pub fn poison(cmd: &mut Command) -> &mut Command {
    cmd.env(POISON.0, POISON.1)
}

/// TRANSCRIPTS-SKIP-NO-ICONV (D-X.197): set on the test commands a gate runs after its own products build (`cargo
/// xtask test`'s workspace tests, `affected`'s xtask steps that wait for the products). An xtask test that finds a
/// product missing then fails instead of skipping (`xtask/tests/test_link`: `built`, `built_program`): the gate
/// built the products, so a missing one is a build that left it out, and `cargo test` hides a passing test's
/// `SKIPPED` line. Steps that may run beside the products build get it removed.
pub const PRODUCTS_BUILT: (&str, &str) = ("NIJI_PRODUCTS_BUILT", "1");

/// The tests that returned early because a tool or capability was missing (MSGFMT-SILENT-PASS): they pass,
/// and nextest hides a passing test's output, so each wrote its `SKIPPED <test set>: <cause>` line to the
/// file `NIJI_SKIP_LOG` names. One heading line with the count, then the sorted distinct lines with how
/// often each occurred; empty when nothing skipped. Then the same for the `COUNT <test set>: <quantity>`
/// lines the cost and count tests write there (COST-TEST-COUNTS: their measured numbers, so a passing gate
/// records them in its log).
fn skip_report(log: &str) -> String {
    let mut out = grouped(log, "SKIPPED ", "tests that skipped part of their checks at run time");
    out.push_str(&grouped(log, "COUNT ", "counts the cost and count tests measured against their bounds"));
    let near: String = log.lines().filter(|l| near_edge(l)).map(|l| format!("WARN near the edge (under 1% headroom): {l}\n")).collect();
    out.push_str(&grouped(&near, "WARN ", "bounds with under 1% headroom (HOT-TEXT-COUNTS-ON-PASS: near the edge, not yet red)"));
    out
}

/// Whether `line` is a bounded count (`COUNT <test set>: <test> [<what>]: <value> of <bound> (headroom <n>, <p>%)`,
/// the tests' `skip_note::bounded`) with less than 1% of its bound left, or over it. Integer arithmetic on the
/// headroom and the bound, so a percent printed as `1.00` from 0.996 cannot hide a near edge. An exact ratchet's
/// line (`skip_note::ratchet`, `(at its ratchet)`) has no headroom and is never one, unless over its bound.
fn near_edge(line: &str) -> bool {
    let Some(rest) = line.strip_prefix("COUNT ") else { return false };
    let Some((head, tail)) = rest.split_once(" (headroom ") else { return false };
    let Some(bound) = head.rsplit_once(": ").and_then(|(_, vb)| vb.split_once(" of ")).and_then(|(_, b)| b.parse::<i128>().ok()) else { return false };
    let Some(room) = tail.split_once(", ").and_then(|(n, _)| n.parse::<i128>().ok()) else { return false };
    bound > 0 && room.saturating_mul(100) < bound
}

/// The lines of `log` that start with `prefix`, sorted, the repeats folded into `(xN)`, under `heading: N`.
fn grouped(log: &str, prefix: &str, heading: &str) -> String {
    let mut lines: Vec<&str> = log.lines().filter(|l| l.starts_with(prefix)).collect();
    if lines.is_empty() {
        return String::new();
    }
    lines.sort_unstable();
    let mut out = format!("{heading}: {}\n", lines.len());
    let mut i = 0;
    while i < lines.len() {
        let n = lines[i..].iter().take_while(|l| **l == lines[i]).count();
        out.push_str(&format!("  {}{}\n", lines[i], if n > 1 { format!(" (x{n})") } else { String::new() }));
        i += n;
    }
    out
}

/// Test threads per CPU the process may use, as `(numerator, denominator)` (GATE-TEST-THREADS).
/// `~/bin/gate` resets the environment, so the slot's `NEXTEST_TEST_THREADS` never reached
/// nextest and the fixed `test-threads` of the config ran 24 tests on a 7- or 12-CPU slot.
/// The ratio is the one measured fastest for the FULL gate on Skylake-SP host's 12-CPU slots with the products
/// shards' `threads-required = 4`: 12 threads 1445 s, 18 threads 1218 s, 24 threads 1206 s
/// (handoff/gate-test-threads.md); many tests wait on children, pipes and timers, so 2 per CPU pays.
pub const TEST_THREADS_PER_CPU: (usize, usize) = (2, 1);

/// nextest's test threads for `cpus` CPUs: `cpus * TEST_THREADS_PER_CPU`, rounded up, at least 1.
pub fn test_threads(cpus: usize) -> usize {
    let (n, d) = TEST_THREADS_PER_CPU;
    (cpus.max(1) * n).div_ceil(d).max(1)
}

/// The test threads to give nextest, or `None` when the caller chose them (`NEXTEST_TEST_THREADS`
/// set, or `--test-threads` / `-j` among the arguments). The CPU count is the process's affinity
/// mask and cgroup quota (`available_parallelism`), so a job pinned to a slot gets that slot's size.
fn chosen_test_threads(args: &[String]) -> Option<usize> {
    pick_test_threads(std::env::var_os("NEXTEST_TEST_THREADS").is_some(), args, std::thread::available_parallelism().ok().map(std::num::NonZeroUsize::get))
}

/// `chosen_test_threads` without the process state: `env_set` = `NEXTEST_TEST_THREADS` is set,
/// `cpus` = the CPUs this process may use (`None` when unknown: nextest's own default then).
fn pick_test_threads(env_set: bool, args: &[String], cpus: Option<usize>) -> Option<usize> {
    if env_set || args.iter().any(|a| a.starts_with("--test-threads") || a.starts_with("-j")) {
        return None;
    }
    cpus.map(test_threads)
}

/// `cargo nextest run <args>`: nextest's report passed through, then the summary lines.
/// The native pass's runner arrives as `pass2::RUNNER_VIA` (`affected`'s `cargo xtask nextest`: cargo runs
/// xtask itself through the target runner, so the runner variable cannot be set on that command) and goes to
/// nextest as the runner variable.
pub fn run(cargo: &str, root: &std::path::Path, args: &[String]) -> Result<(), String> {
    run_adding(cargo, root, args, &[])
}

/// [`run`] with `env` added (the gate's [`PRODUCTS_BUILT`]).
pub fn run_adding(cargo: &str, root: &std::path::Path, args: &[String], env: &[(&str, &str)]) -> Result<(), String> {
    run_adding_hooked(cargo, root, args, env, None)
}

/// [`run_adding`] with [`run_hooked`]'s `on_start`.
pub fn run_adding_hooked(cargo: &str, root: &std::path::Path, args: &[String], env: &[(&str, &str)], on_start: Option<&mut dyn FnMut()>) -> Result<(), String> {
    let mut all = env.to_vec();
    let via = std::env::var(crate::pass2::RUNNER_VIA);
    if let Ok(r) = &via {
        all.push((crate::pass2::RUNNER_VAR, r));
    }
    run_hooked(cargo, root, args, &all, on_start)
}

/// [`run`] with `env` added to nextest's environment (the native pass's runner).
pub fn run_with(cargo: &str, root: &std::path::Path, args: &[String], env: &[(&str, &str)]) -> Result<(), String> {
    run_hooked(cargo, root, args, env, None)
}

/// Whether `line` is nextest's `Starting N tests across M binaries`: its build has ended (cargo's lock on the target
/// directory is free) and the tests run (GATE-VARIANT-BUILD-OVERLAP).
pub fn run_started(line: &str) -> bool {
    let t = line.trim_start();
    t.starts_with("Starting ") && t.contains(" tests across ")
}

/// [`run_with`], calling `on_start` once when the tests start ([`run_started`]).
pub fn run_hooked(cargo: &str, root: &std::path::Path, args: &[String], env: &[(&str, &str)], mut on_start: Option<&mut dyn FnMut()>) -> Result<(), String> {
    let mut cmd = Command::new(cargo);
    cmd.envs(env.iter().copied());
    // One file per run: `affected --run` runs several crates' steps side by side, and a shared file was emptied
    // by each step's start, losing the lines of the steps already running (COST-TEST-COUNTS).
    let skip_log = root.join(format!("target/niji-skips-{}.log", std::process::id()));
    let _ = std::fs::remove_file(&skip_log);
    poison(&mut cmd).current_dir(root).args(["nextest", "run"]).args(args).env("NIJI_SKIP_LOG", &skip_log).stderr(Stdio::piped());
    if let Some(t) = chosen_test_threads(args) {
        eprintln!("nextest: {t} test threads ({}/{} per CPU of this process)", TEST_THREADS_PER_CPU.0, TEST_THREADS_PER_CPU.1);
        cmd.env("NEXTEST_TEST_THREADS", t.to_string());
    }
    let mut child = cmd.spawn().map_err(|e| format!("cannot run {cmd:?}: {e}"))?;
    let mut tally = Tally::default();
    if let Some(err) = child.stderr.take() {
        let mut echo = std::io::stderr().lock();
        for l in BufReader::new(err).split(b'\n') {
            let Ok(l) = l else { break };
            let _ = echo.write_all(&l);
            let _ = echo.write_all(b"\n");
            let s = String::from_utf8_lossy(&l);
            if on_start.is_some() && run_started(&s)
                && let Some(f) = on_start.take() {
                    f();
                }
            tally.line(&s);
        }
    }
    let status = child.wait().map_err(|e| format!("cannot wait for {cmd:?}: {e}"))?;
    let report = skip_report(&std::fs::read_to_string(&skip_log).unwrap_or_default());
    let _ = std::fs::remove_file(&skip_log);
    print!("{report}{}", tally.report(status.success()));
    let _ = std::io::stdout().flush();
    if status.success() { Ok(()) } else { Err(format!("{cmd:?} failed: {status}")) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_threads_follow_the_cpu_count() {
        // no spec clause: gate tooling (GATE-TEST-THREADS), not libc behaviour.
        let (n, d) = TEST_THREADS_PER_CPU;
        assert_eq!(test_threads(0), test_threads(1));
        assert!(test_threads(1) >= 1);
        assert_eq!(test_threads(12), (12 * n).div_ceil(d));
        assert!(test_threads(7) <= test_threads(12));
        assert_eq!(test_threads(12), CI_SLOT_TEST_THREADS);
    }

    /// The measured best for the 12-CPU CI slot (handoff/gate-test-threads.md); a ratio change re-measures.
    const CI_SLOT_TEST_THREADS: usize = 24;

    #[test]
    fn the_caller_s_choice_of_test_threads_wins() {
        // no spec clause: gate tooling (GATE-TEST-THREADS), not libc behaviour.
        let none: Vec<String> = Vec::new();
        assert_eq!(pick_test_threads(false, &none, Some(12)), Some(CI_SLOT_TEST_THREADS));
        assert_eq!(pick_test_threads(false, &none, None), None);
        assert_eq!(pick_test_threads(true, &none, Some(12)), None);
        for a in ["--test-threads=3", "--test-threads", "-j", "-j3"] {
            assert_eq!(pick_test_threads(false, &[String::from("--no-fail-fast"), String::from(a)], Some(12)), None, "{a}");
        }
        assert_eq!(pick_test_threads(false, &[String::from("--no-fail-fast")], Some(7)), Some(test_threads(7)));
    }

    #[test]
    fn the_interposed_suite_keeps_every_target_that_checks_the_export_feature() {
        // Trace: no spec clause (PASS2-NATIVE-RUNNER, ruling #6820; PASS2-NATIVE-POISON, D-X.137: the suite's membership).
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().map(std::path::Path::to_path_buf).unwrap_or_default();
        // Every target of the suite's packages that checks the export feature, or calls `reallocarray`
        // (by symbol only with `export`) or `mcheck` (the `VIRGIN` bit), is in the suite.
        let mut kept = 0;
        for (c, dir) in SUITE_DIRS {
            for e in std::fs::read_dir(root.join(dir).join("tests")).unwrap().flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                let Some(t) = name.strip_suffix(".rs") else { continue };
                let src = std::fs::read_to_string(e.path()).unwrap();
                if ["feature = \"export\"", "::reallocarray(", "::mcheck("].iter().any(|p| src.contains(p)) {
                    assert!(interposed(c, t), "{c}::{t} reaches code `export` compiles differently: it belongs to the interposed suite");
                    kept += 1;
                }
            }
        }
        assert!(kept >= 5, "the scan found {kept} targets: the suite's sources moved?");
        for (c, t) in INTERPOSED {
            let dir = SUITE_DIRS.iter().find(|(k, _)| k == c).map(|(_, d)| *d).unwrap_or_else(|| panic!("{c} is not a suite package"));
            assert!(root.join(dir).join(format!("tests/{t}.rs")).exists(), "{c}::{t}: no such target");
        }
        for t in ["heap_threads", "s29_rpc_clnt_svc_stubs", "tb_foreign_words", "tb_foreign_low_words", "heap_foreign_pair_cost", "pass2_native_process"] {
            assert!(interposed("niji-boundary", t), "{t}");
        }
        assert!(interposed("niji-boundary", "") && !interposed("niji", "") && interposed("niji", "s03_memory_clauses"));
        assert!(!interposed("niji", "hot_text_products") && !interposed("niji-math", "special_cr"));
        assert!(!interposed("niji-boundary", "s04_strings_symbols") && !interposed("niji", "s04_strings_clauses"), "a target that needs only poisoned C-family blocks runs natively only");
        let runs = interposed_runs(&root).unwrap();
        assert_eq!(runs[0][..3], ["-p", "niji-boundary", "--lib"]);
        assert_eq!(runs[1][..2], ["-p", "niji"]);
        assert!(runs[1].iter().skip(2).step_by(2).all(|a| a == "--test"), "niji's unit tests run natively only");
        assert!(runs[1].iter().any(|a| a == "s03_memory_clauses") && !runs[1].iter().any(|a| a == "s27_dynlink_clauses"));
        assert!(runs[0].iter().any(|a| a == "tb_foreign_words") && !runs[0].iter().any(|a| a == "uapi_vs_abi"));
    }

    #[test]
    fn pass0_only_targets_are_pure_rust() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().map(std::path::Path::to_path_buf).unwrap_or_default();
        for (c, t) in PASS0_ONLY {
            let dir = c.strip_prefix("niji-").unwrap_or(c);
            let tests = root.join(format!("crates/{dir}/tests"));
            let src = std::fs::read_to_string(tests.join(format!("{t}.rs"))).unwrap_or_else(|e| panic!("{c}::{t}: {e}"));
            let why = pass0_violations(&src, &|inc| std::fs::read_to_string(tests.join(inc)).ok());
            assert!(why.is_empty(), "{c}::{t}: {why:?}: a target that touches C code or a C program runs in both passes");
        }
        assert!(pass0_only("niji-math", "special_cr") && !pass0_only("niji-math", "special_ld_products"));
    }

    #[test]
    fn products_targets_run_in_the_second_pass_only_when_listed() {
        // no spec clause: gate tooling (PASS2-PRODUCTS-ONCE, D-X.161), not libc behaviour.
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().map(std::path::Path::to_path_buf).unwrap_or_default();
        // A kept target that was renamed or removed would leave the list silently empty of it.
        for &(c, t) in PASS2_PRODUCTS {
            let dir = if c == "niji" { "core" } else { c.strip_prefix("niji-").unwrap_or(c) };
            // A module of an area binary (PRODUCTS-AREA-BINARIES) is a file of its area's directory.
            let l = crate::products_area::locate(c, t);
            let file = match l.module {
                Some(m) => format!("crates/{dir}/tests/{}/{m}.rs", l.binary),
                None => format!("crates/{dir}/tests/{t}.rs"),
            };
            assert!(root.join(file).is_file(), "{c}::{t} is listed in PASS2_PRODUCTS but has no source");
            assert!(t.ends_with(PRODUCTS_SUFFIX) && !products_once(c, t) && !first_pass_only(c, t), "{c}::{t} must stay in the second pass");
        }
        // Every other module of an area binary runs once.
        let p = crate::products_area::PACKAGE;
        for (c, t) in [(p, "aio_products"), (p, "complex_products"), (p, "special_ld_products"), (p, "failinject_products")] {
            assert!(products_once(c, t) && first_pass_only(c, t), "{c}::{t} must run in the first pass only");
        }
        // A `*_products` target outside the area binaries runs in both passes: the filter names
        // area binaries only, and the pass split of `affected` must agree with it.
        for (c, t) in [("niji", "s03_memory_clauses"), ("niji", "products_table"), ("niji-boundary", "heap_threads"), ("niji", "aio_products"), ("niji", "a_new_products"), ("niji-math", "hot_text_products"), (p, "runtime"), (p, "a_new_products")] {
            assert!(!products_once(c, t) && !first_pass_only(c, t), "{c}::{t} is not a products module");
        }
        assert!(first_pass_only("niji-math", "special_cr") && !products_once("niji-math", "special_cr"));
        let products = "binary_id(niji-math::special_cr) | binary_id(niji-math::mp_kernels) | ((binary_id(niji-products::image) | binary_id(niji-products::math) | binary_id(niji-products::runtime) | binary_id(niji-products::system) | binary_id(niji-products::text)) & not ((binary_id(niji-products::image) & test(/^heap_meta_products::/)) | (binary_id(niji-products::image) & test(/^hot_text_products::/)) | (binary_id(niji-products::runtime) & test(/^timers_products::/))))";
        let base = format!("{products} | test(/_products_table$/) | {}", later_shards_term(|_, _| true).unwrap_or_default());
        assert_eq!(pass1_filter(&[], &[]).unwrap_or_default(), ["-E".to_string(), format!("not ({base})")]);
        assert_eq!(pass1_filter(&["-E".to_string(), "test(x)".to_string()], &[]), None);
        // A run-once binary already left out by a rule is not repeated; an area binary is.
        let once = ["niji-math::special_cr", "niji-math::fast64", "niji-products::runtime", "niji-math::mp_kernels", "niji-products::image"].map(str::to_string);
        assert_eq!(pass1_filter(&[], &once).unwrap_or_default()[1], format!("not ({base} | binary_id(niji-math::fast64) | binary_id(niji-products::runtime) | binary_id(niji-products::image))"));
    }

    /// The `binary_id(..)` and `package(..)` arguments of filterset `expr`, in order.
    fn named_sets(expr: &str) -> Vec<(&'static str, &str)> {
        let mut out = Vec::new();
        for kind in ["binary_id", "package"] {
            let open = format!("{kind}(");
            for (i, _) in expr.match_indices(&open) {
                // `binary_id(` also ends `..binary_id(`; a `package(` inside a longer word is not a term.
                if expr[..i].ends_with(|c: char| c.is_ascii_alphanumeric() || c == '_') {
                    continue;
                }
                let rest = &expr[i + open.len()..];
                out.push((kind, rest.split_once(')').map_or(rest, |(a, _)| a)));
            }
        }
        out
    }

    #[test]
    fn filter_terms_name_binaries() {
        // no spec clause: gate tooling (PRODUCTS-AREA-BINARIES). nextest refuses the whole filterset when one
        // `binary_id(..)` or `package(..)` term matches nothing, so the native step would fail before any test runs.
        // Every such term of the native filters names a test binary or package of the workspace, by name.
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().map(std::path::Path::to_path_buf).unwrap_or_default();
        let manifest = std::fs::read_to_string(root.join("Cargo.toml")).unwrap();
        let members = manifest.split_once("members = [").and_then(|(_, r)| r.split_once(']')).map(|(m, _)| m).unwrap_or_default();
        // `<package>` with a library and `<package>::<test target>` (a `tests/<t>.rs` or `tests/<t>/main.rs`).
        let mut known = std::collections::BTreeSet::new();
        for dir in members.split(',').map(|m| m.trim().trim_matches('"')).filter(|m| !m.is_empty()) {
            let text = std::fs::read_to_string(root.join(dir).join("Cargo.toml")).unwrap();
            let name = text.lines().find_map(|l| l.strip_prefix("name = \"")).and_then(|n| n.split_once('"')).map(|(n, _)| n.to_string()).unwrap();
            known.insert(format!("package:{name}"));
            if root.join(dir).join("src/lib.rs").is_file() {
                known.insert(format!("binary_id:{name}"));
            }
            for e in std::fs::read_dir(root.join(dir).join("tests")).into_iter().flatten().flatten() {
                let f = e.file_name().to_string_lossy().into_owned();
                let t = f.strip_suffix(".rs").map(str::to_string).or_else(|| e.path().join("main.rs").is_file().then_some(f));
                known.extend(t.map(|t| format!("binary_id:{name}::{t}")));
            }
        }
        assert!(known.contains("binary_id:niji-products::runtime") && known.contains("binary_id:niji-math::special_cr"), "the tree scan found {} names", known.len());
        let mut filters = pass1_filter(&[], &[]).unwrap_or_default();
        for (c, _) in SUITE_DIRS {
            filters.extend(pass2_filter(c, &PASS2_SHARD0.iter().map(|f| f.1).collect::<Vec<_>>()));
        }        let mut checked = 0;
        let mut bad = Vec::new();
        for (kind, arg) in filters.iter().filter(|f| *f != "-E").flat_map(|f| named_sets(f)) {
            checked += 1;
            if !known.contains(&format!("{kind}:{arg}")) {
                bad.push(format!("{kind}({arg}) matches no binary of the workspace (a pattern or a removed or renamed target; name the binaries)"));
            }
        }
        assert!(checked >= 10, "only {checked} terms found: {filters:?}");
        assert!(bad.is_empty(), "{bad:#?}");
        // The scan's own judge: a pattern and a removed binary are refused.
        assert_eq!(named_sets("binary_id(/_products$/) | (package(niji) & test(=x))"), [("binary_id", "/_products$/"), ("package", "niji")]);
        assert!(!known.contains("binary_id:/_products$/") && !known.contains("binary_id:niji::aio_products"));
    }

    #[test]
    fn the_second_pass_runs_the_first_shard_only_of_the_listed_kernel_sweeps() {
        // no spec clause: gate tooling (PASS2-KERNEL-SHARD0, D-X.167), not libc behaviour.
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().map(std::path::Path::to_path_buf).unwrap_or_default();
        // Every listed name is a test of its target, the first shard included (a renamed shard
        // would leave the filter matching nothing), and the first shard is never left out.
        for &(c, t, family, first, later) in PASS2_SHARD0 {
            let dir = c.strip_prefix("niji-").unwrap_or(c);
            let src = std::fs::read_to_string(root.join(format!("crates/{dir}/tests/{t}.rs"))).unwrap_or_default();
            assert!(!later.is_empty() && !later.contains(&first), "{c}::{t} {family}: the first shard {first} must stay in the second pass");
            for s in std::iter::once(&first).chain(later) {
                let found = match family.strip_suffix("::") {
                    Some(module) => src.contains(&format!("shards!({module},")) && src.contains(&format!("fn {s}()")),
                    None => src.contains(&format!("fn {family}{s}()")),
                };
                assert!(found, "{c}::{t}: no test {family}{s}");
            }
        }
        // The exact term: per target, its later shards by full name; the first shards are not in it.
        let names = |f: &str, ss: &[&str]| ss.iter().map(|s| format!("test(={f}{s})")).collect::<Vec<_>>();
        let mut strstr = Vec::new();
        for f in ["strstr_matches_a_naive_search_at_every_length_position_and_alignment::", "strcasestr_matches_a_naive_search_in_the_c_locale::", "strcasestr_matches_a_naive_search_in_a_utf8_locale::"] {
            strstr.extend(names(f, &["m_16_to_31", "m_32_to_47", "m_48_to_70"]));
        }
        let compare = names("compares_match_a_byte_loop_at_every_size_alignment_and_difference_in_each_build_", &["1", "2", "3", "4"]);
        let strstr = format!("(binary_id(niji-boundary::strstr_find) & ({}))", strstr.join(" | "));
        let compare = format!("(binary_id(niji-boundary::small_compare) & ({}))", compare.join(" | "));
        assert_eq!(later_shards_term(|_, _| true), Some(format!("{strstr} | {compare}")));
        let term = later_shards_term(|_, _| true).unwrap_or_default();
        assert!(!term.contains("m_0_to_15") && !term.contains("difference_in_each_build_0)"), "{term}");
        // The second pass's filter leaves them out; affected's native pass only for the selected targets.
        assert!(pass1_filter(&[], &[]).unwrap_or_default()[1].contains(&format!(" | {strstr} | {compare})")));
        let table = products_table_term();
        assert_eq!(pass2_filter("niji-boundary", &["small_compare", "heap_threads"]), ["-E".to_string(), format!("not ({table} | {compare})")]);
        assert_eq!(pass2_filter("niji-boundary", &["strstr_find", "small_compare"]), ["-E".to_string(), format!("not ({table} | {strstr} | {compare})")]);
        assert_eq!(pass2_filter("niji-boundary", &["heap_threads"]), ["-E".to_string(), format!("not ({table})")]);
        assert_eq!(pass2_filter("niji", &["strstr_find", "small_compare"]), ["-E".to_string(), format!("not ({table})")]);
        assert_eq!(table, "test(/_products_table$/)");
    }

    #[test]
    fn pass0_only_includes_are_listed_and_scanned() {
        // no spec clause: gate tooling (#889, TVA-MATH-VERDICT-CACHE-2, D-10.57), not libc behaviour.
        let listed = PASS0_INCLUDES[0];
        let target = format!("use x::y;\n#[path = \"{listed}\"]\nmod verdict;\n");
        let with = |text: &'static str| move |inc: &str| (inc == listed).then(|| text.to_string());
        let pure = "//! Included with `#[path]` by the sweeps.\nuse std::fs;\n";
        assert_eq!(pass0_violations(&target, &with(pure)), Vec::<String>::new(), "a listed include of pure Rust");
        assert_eq!(pass0_violations("fn f() {}\n", &|_: &str| None), Vec::<String>::new(), "no include at all");
        let why = pass0_violations(&target, &with("use std::process::Command;\n"));
        assert!(why.iter().any(|w| w.contains(listed) && w.contains("`Command`")), "an include that runs a program: {why:?}");
        let why = pass0_violations(&target, &with("#[path = \"other.rs\"]\nmod other;\n"));
        assert!(why.iter().any(|w| w.contains("includes `other.rs`")), "an include's own include: {why:?}");
        let why = pass0_violations(&target, &|_: &str| None);
        assert!(why.iter().any(|w| w.contains("cannot be read")), "an unreadable include: {why:?}");
        let other = "#[path = \"../../core/tests/support/verdict_programs.rs\"]\nmod verdict_programs;\n";
        let why = pass0_violations(other, &with(pure));
        assert!(why.iter().any(|w| w.contains("verdict_programs.rs") && w.contains("not in PASS0_INCLUDES")), "an unlisted include: {why:?}");
        let why = pass0_violations("unsafe extern \"C\" { fn f(); }\n", &with(pure));
        assert!(why.iter().any(|w| w.starts_with("the target uses `extern \"C\"`")), "a banned use in the target: {why:?}");
    }

    #[test]
    fn a_binary_holding_boundary_code_is_never_run_once() {
        // no spec clause: gate tooling (CI-GATE-DIET), not libc behaviour.
        assert!(may_hold_boundary_code(Some(b"\x7fELF..._ZN13niji_boundary6export6malloc17h0E...")));
        assert!(may_hold_boundary_code(Some(b"_RNvNtCs1_13niji_boundary4exp6malloc")));
        assert!(may_hold_boundary_code(Some(b"")), "an empty binary is not proof of anything");
        assert!(may_hold_boundary_code(None), "an unreadable binary runs in both passes");
        assert!(!may_hold_boundary_code(Some(b"\x7fELF..._ZN9niji_math7special2j017h0E niji-boundary crates/boundary")));
        // This test binary is xtask's: it names the marker in its literals, so it is never skipped.
        assert!(may_hold_boundary_code(std::fs::read(std::env::current_exe().unwrap_or_default()).ok().as_deref()));
        let json = r#"{"rust-build-meta":{},"rust-binaries":{"niji-math::fast64":{"binary-id":"niji-math::fast64","binary-name":"fast64","package-id":"p","kind":"test","binary-path":"/t/fast64-ab","build-platform":"target"},"niji":{"binary-id":"niji","binary-name":"niji","package-id":"q","kind":"lib","binary-path":"/t/niji-cd","build-platform":"target"}}}"#;
        let b = |a: &str, p: &str, k: &str| (a.to_string(), p.to_string(), k.to_string());
        assert_eq!(listed_binaries(json), [b("niji-math::fast64", "/t/fast64-ab", "p"), b("niji", "/t/niji-cd", "q")]);
        assert!(listed_binaries("not json").is_empty());
    }

    /// A `cargo metadata` output in cargo's layout: `a` reaches niji-boundary through `b`, `t`
    /// (a tool) depends on nothing, niji-boundary depends on itself as a dev-dependency.
    const METADATA: &str = r#"{"packages":[{"name":"a","version":"0.0.0","id":"path+file:///w/a#0.0.0","dependencies":[{"name":"b","source":null,"req":"*"}]},{"name":"b","version":"0.0.0","id":"path+file:///w/b#0.0.0","dependencies":[{"name":"niji-boundary","source":null,"req":"*"}]},{"name":"niji-boundary","version":"0.0.0","id":"path+file:///w/crates/boundary#niji-boundary@0.0.0","dependencies":[]},{"name":"t","version":"0.0.0","id":"path+file:///w/t#0.0.0","dependencies":[]}],"workspace_members":[],"resolve":{"nodes":[{"id":"path+file:///w/a#0.0.0","dependencies":["path+file:///w/b#0.0.0"],"deps":[{"name":"b","pkg":"path+file:///w/b#0.0.0","dep_kinds":[{"kind":"dev","target":null}]}],"features":[]},{"id":"path+file:///w/b#0.0.0","dependencies":["path+file:///w/crates/boundary#niji-boundary@0.0.0"],"deps":[],"features":[]},{"id":"path+file:///w/crates/boundary#niji-boundary@0.0.0","dependencies":["path+file:///w/crates/boundary#niji-boundary@0.0.0"],"deps":[],"features":[]},{"id":"path+file:///w/t#0.0.0","dependencies":[],"deps":[],"features":[]}],"root":null},"target_directory":"/w/target","version":1}"#;

    #[test]
    fn a_package_reaching_boundary_through_another_is_not_independent() {
        // no spec clause: gate tooling (TVA-XTASK-RUN-ONCE), not libc behaviour.
        let g = PackageGraph::parse(METADATA).expect("graph");
        assert_eq!(g.boundary, "path+file:///w/crates/boundary#niji-boundary@0.0.0");
        assert!(g.reaches_boundary("path+file:///w/a#0.0.0"), "a -> b -> niji-boundary");
        assert!(g.reaches_boundary("path+file:///w/b#0.0.0"));
        assert!(g.reaches_boundary(&g.boundary.clone()));
        assert!(g.reaches_boundary("path+file:///w/unknown#0.0.0"), "a package outside the graph may depend on it");
        assert!(!g.reaches_boundary("path+file:///w/t#0.0.0"));
        // Through the decision, with the marker in both binaries: only the graph frees `t`.
        let marked = || Some(b"_ZN13niji_boundary3foo".to_vec());
        assert_eq!(run_once_reason("path+file:///w/a#0.0.0", Some(&g), marked), None);
        assert_eq!(run_once_reason("path+file:///w/t#0.0.0", Some(&g), marked), Some("no dependency on niji-boundary"));
        assert_eq!(run_once_reason("", Some(&g), marked), None, "a binary without a package id is not proven independent");
        assert!(PackageGraph::parse("not json").is_none());
        assert!(PackageGraph::parse(&METADATA.replace("\"name\":\"niji-boundary\",", "\"name\":\"other\",")).is_none(), "no niji-boundary package = no graph");
    }

    /// `x` (a tool, like xtask) depends on `r`, which has niji-boundary as a dev-dependency only (like
    /// niji-rt); `m` has it as a dev and a normal dependency, `s` as a dev and a build-dependency, `u` names
    /// it in `dependencies` without a `deps` entry; `xm`, `xs`, `xu` depend normally on `m`, `s`, `u`.
    const METADATA_DEV: &str = r#"{"packages":[{"name":"niji-boundary","version":"0.0.0","id":"path+file:///w/crates/boundary#niji-boundary@0.0.0","dependencies":[]}],"workspace_members":[],"resolve":{"nodes":[{"id":"path+file:///w/crates/boundary#niji-boundary@0.0.0","dependencies":[],"deps":[],"features":[]},{"id":"path+file:///w/x#0.0.0","dependencies":["path+file:///w/r#0.0.0"],"deps":[{"name":"r","pkg":"path+file:///w/r#0.0.0","dep_kinds":[{"kind":null,"target":null}]}],"features":[]},{"id":"path+file:///w/r#0.0.0","dependencies":["path+file:///w/crates/boundary#niji-boundary@0.0.0"],"deps":[{"name":"niji_boundary","pkg":"path+file:///w/crates/boundary#niji-boundary@0.0.0","dep_kinds":[{"kind":"dev","target":null}]}],"features":[]},{"id":"path+file:///w/m#0.0.0","dependencies":["path+file:///w/crates/boundary#niji-boundary@0.0.0"],"deps":[{"name":"niji_boundary","pkg":"path+file:///w/crates/boundary#niji-boundary@0.0.0","dep_kinds":[{"kind":"dev","target":null},{"kind":null,"target":null}]}],"features":[]},{"id":"path+file:///w/s#0.0.0","dependencies":["path+file:///w/crates/boundary#niji-boundary@0.0.0"],"deps":[{"name":"niji_boundary","pkg":"path+file:///w/crates/boundary#niji-boundary@0.0.0","dep_kinds":[{"kind":"dev","target":null},{"kind":"build","target":null}]}],"features":[]},{"id":"path+file:///w/u#0.0.0","dependencies":["path+file:///w/crates/boundary#niji-boundary@0.0.0"],"features":[]},{"id":"path+file:///w/xm#0.0.0","dependencies":["path+file:///w/m#0.0.0"],"deps":[{"name":"m","pkg":"path+file:///w/m#0.0.0","dep_kinds":[{"kind":null,"target":null}]}],"features":[]},{"id":"path+file:///w/xs#0.0.0","dependencies":["path+file:///w/s#0.0.0"],"deps":[{"name":"s","pkg":"path+file:///w/s#0.0.0","dep_kinds":[{"kind":null,"target":null}]}],"features":[]},{"id":"path+file:///w/xu#0.0.0","dependencies":["path+file:///w/u#0.0.0"],"deps":[{"name":"u","pkg":"path+file:///w/u#0.0.0","dep_kinds":[{"kind":null,"target":null}]}],"features":[]}],"root":null},"target_directory":"/w/target","version":1}"#;

    #[test]
    fn a_dev_dependency_further_down_is_not_linked() {
        // no spec clause: gate tooling (GATE-TEST-TIME), not libc behaviour. Cargo links a package's
        // dev-dependencies only into that package's own test targets.
        let g = PackageGraph::parse(METADATA_DEV).expect("graph");
        assert!(g.reaches_boundary("path+file:///w/r#0.0.0"), "r's own tests link its dev-dependency");
        assert!(!g.reaches_boundary("path+file:///w/x#0.0.0"), "x links r, never r's dev-dependencies");
        assert!(g.reaches_boundary("path+file:///w/xm#0.0.0"), "m depends on it normally as well");
        assert!(g.reaches_boundary("path+file:///w/xs#0.0.0"), "dev and build: counts as linked (only an all-dev dependency is left out)");
        assert!(g.reaches_boundary("path+file:///w/xu#0.0.0"), "no deps entry: the dependency counts as linked");
        let marked = || Some(b"_ZN13niji_boundary3foo".to_vec());
        assert_eq!(run_once_reason("path+file:///w/x#0.0.0", Some(&g), marked), Some("no dependency on niji-boundary"));
        assert_eq!(run_once_reason("path+file:///w/r#0.0.0", Some(&g), marked), None);
    }

    #[test]
    fn without_a_package_graph_only_the_bytes_decide() {
        // no spec clause: gate tooling (TVA-XTASK-RUN-ONCE), not libc behaviour.
        let marked = || Some(b"_ZN13niji_boundary3foo".to_vec());
        let clean = || Some(b"_ZN9niji_math3foo".to_vec());
        assert_eq!(run_once_reason("path+file:///w/t#0.0.0", None, marked), None, "metadata unreadable: a marked binary runs in both passes");
        assert_eq!(run_once_reason("path+file:///w/t#0.0.0", None, || None), None, "metadata unreadable, binary unreadable: both passes");
        assert_eq!(run_once_reason("path+file:///w/t#0.0.0", None, clean), Some("no `niji_boundary` in the binary"));
        let g = PackageGraph::parse(METADATA).expect("graph");
        assert_eq!(run_once_reason("path+file:///w/a#0.0.0", Some(&g), clean), Some("no `niji_boundary` in the binary"), "a dependent package's binary without the marker keeps the byte rule");
    }

    #[test]
    fn skips_are_listed_with_counts() {
        assert_eq!(skip_report(""), "");
        assert_eq!(skip_report("noise\n"), "");
        let r = skip_report("SKIPPED b: no msgfmt\nSKIPPED a: no cc\nSKIPPED b: no msgfmt\n");
        assert_eq!(r, "tests that skipped part of their checks at run time: 3\n  SKIPPED a: no cc\n  SKIPPED b: no msgfmt (x2)\n");
    }

    #[test]
    fn measured_counts_follow_the_skips_in_the_report() {
        // no spec clause: gate tooling (COST-TEST-COUNTS), not libc behaviour.
        let r = skip_report("COUNT p: pair 1911 (bound 2100)\nSKIPPED a: no cc\nnoise\nCOUNT h: true 9 faults\n");
        assert_eq!(r, "tests that skipped part of their checks at run time: 1\n  SKIPPED a: no cc\ncounts the cost and count tests measured against their bounds: 2\n  COUNT h: true 9 faults\n  COUNT p: pair 1911 (bound 2100)\n");
        assert_eq!(skip_report("COUNT p: pair 1911\n"), "counts the cost and count tests measured against their bounds: 1\n  COUNT p: pair 1911\n", "counts without skips");
    }

    #[test]
    fn bounds_under_one_percent_headroom_are_warned_in_the_summary() {
        // no spec clause: gate tooling (HOT-TEXT-COUNTS-ON-PASS), not libc behaviour. The fixture holds a bound
        // forced near its edge (13100 of 13182: 82 left, 0.62%), one over it, one exactly at 1% (not warned)
        // and one far from it; exact ratchets at and under their bound (ruling #9998) are not near edges.
        let near = "COUNT h: init_dyn [dynamic empty main, release]: 13100 of 13182 (headroom 82, 0.62%); ratio in 1/10000";
        let over = "COUNT h: t [x: y]: 1330 of 1318 (headroom -12, -0.91%)";
        let at = "COUNT h: t [one percent]: 9900 of 10000 (headroom 100, 1.00%)";
        let far = "COUNT h: t [far]: 50 of 100 (headroom 50, 50.00%)";
        let ratchets = "COUNT h: t [dynamic empty, openat]: 5 of 5 (at its ratchet)\nCOUNT h: t [r]: 23 of 25 (2 under its ratchet: lower the bound to 23)";
        let r = skip_report(&format!("{near}\n{over}\n{at}\n{far}\n{ratchets}\nCOUNT p: pair 1911 (bound 2100)\nCOUNT z: t [zero]: 0 of 0 (headroom 0, 0.00%)\n"));
        let warns: Vec<&str> = r.lines().filter(|l| l.trim_start().starts_with("WARN ")).collect();
        assert_eq!(warns, [format!("  WARN near the edge (under 1% headroom): {near}"), format!("  WARN near the edge (under 1% headroom): {over}")], "{r}");
        assert!(r.contains("bounds with under 1% headroom (HOT-TEXT-COUNTS-ON-PASS: near the edge, not yet red): 2\n"), "{r}");
        assert!(!skip_report(&format!("{at}\n{far}\n")).contains("WARN"), "no near bound, no WARN heading");
    }

    #[test]
    fn counts_and_failures_from_a_report() {
        let mut t = Tally::default();
        for l in [
            "        PASS [   0.004s] (  1/345) niji::s01_startup_clauses s01_1_a",
            "        FAIL [   1.250s] (  2/345) niji-boundary::nscache cache_window",
            "     SIGSEGV [   0.100s] niji::aio_products aio_equals_the_reference",
            "     TIMEOUT [ 600.000s] (  4/345) niji::dns_products dns_equals_the_reference",
            "  stdout ---",
            "     Summary [ 812.345s] 345 tests run: 341 passed (2 slow), 2 failed, 1 timed out, 7 skipped",
            "        FAIL [   1.250s] (  2/345) niji-boundary::nscache cache_window",
        ] {
            t.line(l);
        }
        assert_eq!((t.passed, t.failed, t.skipped, t.seconds.as_str()), (341, 3, 7, "812.345s"));
        assert_eq!(t.failures, ["niji-boundary::nscache cache_window", "niji::aio_products aio_equals_the_reference", "niji::dns_products dns_equals_the_reference"]);
        let r = t.report(false);
        assert!(r.contains("---- niji-boundary::nscache cache_window stdout ----\n"));
        assert!(r.ends_with("test result: FAILED. 341 passed; 3 failed; 7 ignored; 0 measured; 0 filtered out; finished in 812.345s (nextest)\n"));
    }

    #[test]
    fn a_clean_run_is_ok_and_a_run_without_summary_is_not() {
        let mut t = Tally::default();
        t.line("     Summary [  12.000s] 10 tests run: 10 passed, 0 skipped");
        assert!(t.report(true).starts_with("test result: ok. 10 passed; 0 failed; 0 ignored;"));
        assert!(Tally::default().report(true).starts_with("test result: FAILED. 0 passed"));
    }
}
