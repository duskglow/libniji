//! PRODUCTS-AREA-BINARIES (D-X.218): where a products test lives. The products tests (end-to-end tests of the built
//! products, once one `crates/*/tests/<name>_products.rs` target each) move into the test-only package
//! [`PACKAGE`] as modules of a few area binaries, `crates/products/tests/<area>/<module>.rs` declared by
//! `tests/<area>/main.rs`. Every tool keeps naming a test set by its logical `(crate, target)`: a moved one is
//! `(niji-products, <module>)`, a test set that is not moved stays `(<crate>, <target>)`. This module is the one map
//! from the logical name to the cargo target and the nextest filter that select it; `affected`, `nextest`, the
//! plants and the records go through it.
//!
//! The table [`AREAS`] is checked against the tree (`areas_match_the_tree`): each area is a directory with a
//! `main.rs` declaring exactly its modules, one file each.

/// The package of the area binaries.
pub const PACKAGE: &str = "niji-products";

/// The area binaries and their modules (each a former `*_products` target of the same name). About 2.5k lines an
/// area: an edit recompiles its area at opt-level 0 (~3 s), a change of the libraries relinks a handful of binaries
/// instead of every products target (PRODUCTS-ONE-BINARY-2's measurements).
pub const AREAS: &[(&str, &[&str])] = &[
    (
        "image",
        &[
            "cold_bss_products",
            "heap_meta_products",
            "hot_text_products",
            "iconv_reloc_products",
            "mallocdbg_products",
            "tool_symtab_products",
        ],
    ),
    (
        "math",
        &[
            "complex_f128_products",
            "complex_ld_cr_products",
            "complex_ld_products",
            "complex_products",
            "elem_f128_products",
            "elem_ld_products",
            "elem_products",
            "exact_products",
            "special_f128_products",
            "special_ld_products",
            "special_products",
            "x87_nan_products",
        ],
    ),
    (
        "runtime",
        &[
            "aio_products",
            "backtrace_products",
            "crt_products",
            "cxx_throw_products",
            "deb_symbols_products",
            "digits_dots_products",
            "failinject_products",
            "forced_unwind_products",
            "gai_down_products",
            "gai_queue_products",
            "gmon_products",
            "hostconf_diag_products",
            "hostconf_env_products",
            "iconv_codespace_products",
            "legacy_default_products",
            "libmvec_products",
            "netaddr_products",
            "ns_parse_products",
            "sonames_products",
            "thread_db_products",
            "timers_products",
        ],
    ),
    (
        "system",
        &[
            "admin_products",
            "catalogs_products",
            "dns_products",
            "fstree_products",
            "mntent_products",
            "netdb_products",
            "noproc_products",
            "nscache_products",
            "patterns_products",
            "posixipc_products",
            "process_products",
            "syslog_products",
            "terminals_products",
            "users_products",
        ],
    ),
    (
        "text",
        &[
            "argp_products",
            "diag_products",
            "env_contract_products",
            "getopt_products",
            "iconv_charmaps_products",
            "iconv_listing_products",
            "iconv_products",
            "langpack_products",
            "locale_products",
            "monetary_products",
            "printf_corpus_products",
            "printf_products",
            "regex_corpus_products",
            "registry_products",
            "scanf_products",
            "stdio_products",
            "timefmt_products",
            "versions_products",
            "wstream_products",
            "zones_products",
        ],
    ),
];

/// Where a logical test set is built and how its tests are told apart from the rest of the binary.
#[derive(Debug, PartialEq, Eq, Clone)]
pub struct Loc {
    /// The cargo package (`-p`).
    pub package: String,
    /// The test target (`--test`): the area for a module, else the target itself.
    pub binary: String,
    /// The module whose tests these are (`<module>::<test>`); `None`: the whole binary.
    pub module: Option<String>,
}

/// The area binary of module `module` of [`PACKAGE`]; `None` when no area declares it.
pub fn area_of(module: &str) -> Option<&'static str> {
    AREAS.iter().find(|(_, ms)| ms.contains(&module)).map(|(a, _)| *a)
}

/// Whether `name` is an area binary of [`PACKAGE`].
pub fn is_area(name: &str) -> bool {
    AREAS.iter().any(|(a, _)| *a == name)
}

/// The modules of area `area` (empty for an unknown one).
pub fn modules_of(area: &str) -> &'static [&'static str] {
    AREAS.iter().find(|(a, _)| *a == area).map_or(&[], |(_, ms)| ms)
}

/// Where test set `(krate, target)` is: a module of [`PACKAGE`] in its area binary, anything else its own binary.
pub fn locate(krate: &str, target: &str) -> Loc {
    match (krate == PACKAGE).then(|| area_of(target)).flatten() {
        Some(area) => Loc { package: PACKAGE.to_string(), binary: area.to_string(), module: Some(target.to_string()) },
        None => Loc { package: krate.to_string(), binary: target.to_string(), module: None },
    }
}

/// The nextest filterset term of test set `(krate, target)`: `binary_id(<package>::<binary>)`, and for a module
/// `& test(/^<module>::/)`.
pub fn nextest_term(krate: &str, target: &str) -> String {
    let l = locate(krate, target);
    match l.module {
        Some(m) => format!("(binary_id({}::{}) & test(/^{m}::/))", l.package, l.binary),
        None => format!("binary_id({}::{})", l.package, l.binary),
    }
}

/// The cargo selection of test sets `targets` of package `krate`: the `--test <binary>` arguments (each binary
/// once, in first-use order), and the modules to keep when every binary named is an area whose selected modules
/// are not all of it (`None`: run every test of the binaries named).
pub fn cargo_selection(krate: &str, targets: &[&str]) -> (Vec<String>, Option<Vec<String>>) {
    let mut bins: Vec<String> = Vec::new();
    let mut modules: Vec<String> = Vec::new();
    let mut whole = false;
    for t in targets {
        let l = locate(krate, t);
        if !bins.contains(&l.binary) {
            bins.push(l.binary.clone());
        }
        match l.module {
            Some(m) => modules.push(m),
            None => whole = true,
        }
    }
    let all = bins.iter().all(|b| modules_of(b).iter().all(|m| modules.iter().any(|s| s == m)));
    let args = bins.into_iter().flat_map(|b| ["--test".to_string(), b]).collect();
    (args, (!whole && !all && !modules.is_empty()).then_some(modules))
}

/// The nextest filter expression keeping only `modules` (`cargo_selection`'s second part).
pub fn modules_filter(modules: &[String]) -> String {
    modules.iter().map(|m| format!("test(/^{m}::/)")).collect::<Vec<_>>().join(" | ")
}

/// The logical test set of a nextest test `<package>::<binary> <test>`: for an area binary, the module the test
/// name starts with; `None` when the binary is an area and the name has no module of it.
pub fn set_of_test(package: &str, binary: &str, test: &str) -> Option<(String, String)> {
    if package == PACKAGE && is_area(binary) {
        let m = test.split("::").next()?;
        return modules_of(binary).contains(&m).then(|| (PACKAGE.to_string(), m.to_string()));
    }
    Some((package.to_string(), binary.to_string()))
}

/// `cargo xtask nextest`'s arguments with every `--test <module>` resolved: a module is named by its logical name
/// (the former `*_products` target), so a caller such as CI's release step names the test set, not the binary it is
/// built in. It becomes `--test <area>` and a filterset keeping its tests (`nextest_term`), ANDed with the caller's
/// own `-E` filtersets; other `--test` targets stay whole (`binary(=<target>)`). Arguments naming no module are
/// returned unchanged. A `-p` other than [`PACKAGE`] beside a module is an error naming the module's place.
pub fn resolve_test_args(args: &[String]) -> Result<Vec<String>, String> {
    let end = args.iter().position(|a| a == "--").unwrap_or(args.len());
    // (flag, value, index of the first token, tokens used) of each value flag this needs.
    let mut found: Vec<(&str, String, usize, usize)> = Vec::new();
    let mut i = 0;
    while i < end {
        let a = args[i].as_str();
        let (flag, inline) = match a.split_once('=') {
            Some((f, v)) if f.starts_with("--") => (f, Some(v)),
            _ => match a.strip_prefix("-p").filter(|v| !v.is_empty()) {
                Some(v) => ("-p", Some(v)),
                None => (a, None),
            },
        };
        let flag = match flag {
            "--test" => "--test",
            "-p" | "--package" => "-p",
            "-E" | "--filterset" | "--filter-expr" => "-E",
            _ => {
                i += 1;
                continue;
            }
        };
        let (value, used) = match inline {
            Some(v) => (v.to_string(), 1),
            None => (args.get(i + 1).filter(|_| i + 1 < end).ok_or_else(|| format!("{a} needs a value"))?.clone(), 2),
        };
        found.push((flag, value, i, used));
        i += used;
    }
    let modules: Vec<&str> = found.iter().filter(|f| f.0 == "--test" && area_of(&f.1).is_some()).map(|f| f.1.as_str()).collect();
    let Some(first) = modules.first() else { return Ok(args.to_vec()) };
    if let Some(p) = found.iter().find(|f| f.0 == "-p" && f.1 != PACKAGE) {
        let area = area_of(first).unwrap_or_default();
        return Err(format!("--test {first}: a module of {PACKAGE}'s area binary `{area}`, not a target of `{}`; name it without -p or with -p {PACKAGE}", p.1));
    }
    let skip: std::collections::BTreeSet<usize> = found.iter().filter(|f| f.0 != "-p").flat_map(|f| f.2..f.2 + f.3).collect();
    let mut out: Vec<String> = args[..end].iter().enumerate().filter(|(i, _)| !skip.contains(i)).map(|(_, a)| a.clone()).collect();
    let (mut bins, mut terms) = (Vec::new(), Vec::new());
    for t in found.iter().filter(|f| f.0 == "--test").map(|f| f.1.as_str()) {
        let (bin, term) = match area_of(t) {
            Some(area) => (area, nextest_term(PACKAGE, t)),
            None => (t, format!("binary(={t})")),
        };
        if !bins.contains(&bin) {
            bins.push(bin);
        }
        terms.push(term);
    }
    out.extend(bins.iter().flat_map(|b| ["--test".to_string(), b.to_string()]));
    let theirs: Vec<String> = found.iter().filter(|f| f.0 == "-E").map(|f| format!("({})", f.1)).collect();
    let ours = terms.join(" | ");
    out.push("-E".to_string());
    out.push(if theirs.is_empty() { ours } else { format!("({ours}) & ({})", theirs.join(" | ")) });
    out.extend(args[end..].iter().cloned());
    eprintln!("nextest: --test {}: resolved to {}", modules.join(", --test "), out.join(" "));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The package's directory, relative to the root.
    const DIR: &str = "crates/products";

    #[test]
    fn areas_match_the_tree() {
        // no spec clause: test tooling (PRODUCTS-AREA-BINARIES), not libc behaviour.
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().map(std::path::Path::to_path_buf).unwrap_or_default();
        let tests = root.join(DIR).join("tests");
        let mut dirs: Vec<String> = std::fs::read_dir(&tests).unwrap().flatten().filter(|e| e.path().is_dir()).map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        dirs.sort();
        let mut names: Vec<&str> = AREAS.iter().map(|(a, _)| *a).collect();
        names.sort_unstable();
        assert_eq!(dirs, names, "every directory of {DIR}/tests is an area of AREAS and back");
        let mut seen = std::collections::BTreeSet::new();
        for (area, modules) in AREAS {
            let main = std::fs::read_to_string(tests.join(area).join("main.rs")).unwrap();
            let mut declared: Vec<&str> = main.lines().filter_map(|l| l.trim().strip_prefix("mod ")?.strip_suffix(';')).collect();
            declared.sort_unstable();
            let mut listed = modules.to_vec();
            listed.sort_unstable();
            assert_eq!(declared, listed, "{area}/main.rs declares the modules AREAS lists");
            let mut files: Vec<String> = std::fs::read_dir(tests.join(area)).unwrap().flatten().filter_map(|e| e.file_name().to_str()?.strip_suffix(".rs").map(str::to_string)).filter(|f| f != "main").collect();
            files.sort();
            assert_eq!(files, listed, "{area}: one file per module and no other");
            for m in *modules {
                assert!(m.ends_with(crate::nextest::PRODUCTS_SUFFIX), "{m}: a products module keeps its `_products` name");
                assert!(seen.insert(*m), "{m} is in two areas");
                for dir in ["crates/core", "crates/math", "crates/boundary"] {
                    assert!(!root.join(dir).join("tests").join(format!("{m}.rs")).exists(), "{m} is also a target of {dir}");
                }
            }
        }
    }

    #[test]
    fn a_module_is_located_in_its_area_and_anything_else_in_place() {
        // no spec clause: test tooling (PRODUCTS-AREA-BINARIES).
        assert_eq!(locate(PACKAGE, "getopt_products"), Loc { package: PACKAGE.into(), binary: "text".into(), module: Some("getopt_products".into()) });
        assert_eq!(locate(PACKAGE, "hot_text_products").binary, "image");
        assert_eq!(locate("niji", "timers_products"), Loc { package: "niji".into(), binary: "timers_products".into(), module: None });
        assert_eq!(locate(PACKAGE, "timers_products").binary, "runtime");
        assert_eq!(nextest_term(PACKAGE, "failinject_products"), "(binary_id(niji-products::runtime) & test(/^failinject_products::/))");
        assert_eq!(locate("niji", "getopt_products").module, None, "only the package's own modules are mapped");
        assert_eq!(nextest_term(PACKAGE, "getopt_products"), "(binary_id(niji-products::text) & test(/^getopt_products::/))");
        assert_eq!(nextest_term("niji", "aio_products"), "binary_id(niji::aio_products)");
    }

    #[test]
    fn a_selection_builds_each_area_once_and_keeps_only_its_modules() {
        // no spec clause: test tooling (PRODUCTS-AREA-BINARIES).
        let (args, keep) = cargo_selection(PACKAGE, &["getopt_products", "printf_products"]);
        assert_eq!(args, ["--test", "text"]);
        assert_eq!(keep, Some(vec!["getopt_products".to_string(), "printf_products".to_string()]));
        assert_eq!(modules_filter(&keep.unwrap_or_default()), "test(/^getopt_products::/) | test(/^printf_products::/)");
        let all: Vec<&str> = modules_of("text").to_vec();
        assert_eq!(cargo_selection(PACKAGE, &all), (vec!["--test".to_string(), "text".to_string()], None), "a whole area needs no filter");
        assert_eq!(cargo_selection("niji", &["aio_products", "s07_locale_clauses"]).1, None);
    }

    #[test]
    fn a_nextest_command_naming_a_module_runs_it_in_its_area() {
        // no spec clause: test tooling (CI's release step names hot_text_products, PRODUCTS-AREA-BINARIES).
        let v = |s: &[&str]| s.iter().map(|a| a.to_string()).collect::<Vec<_>>();
        let hot = "(binary_id(niji-products::image) & test(/^hot_text_products::/))";
        assert_eq!(resolve_test_args(&v(&["--test", "hot_text_products", "--failure-output", "final"])), Ok(v(&["--failure-output", "final", "--test", "image", "-E", hot])));
        assert_eq!(resolve_test_args(&v(&["-p", PACKAGE, "--test=hot_text_products"])), Ok(v(&["-p", PACKAGE, "--test", "image", "-E", hot])));
        let plain = v(&["-p", "niji", "--test", "s23_time_clauses", "-E", "test(/x/)", "--", "--test", "hot_text_products"]);
        assert_eq!(resolve_test_args(&plain), Ok(plain.clone()), "no module before `--`: unchanged");
        let mixed = resolve_test_args(&v(&["--test", "hot_text_products", "--test", "s23_time_clauses", "--test", "cold_bss_products", "-E", "test(/a/)", "--filterset=test(/b/)", "--", "--nocapture"]));
        let cold = "(binary_id(niji-products::image) & test(/^cold_bss_products::/))";
        assert_eq!(mixed, Ok(v(&["--test", "image", "--test", "s23_time_clauses", "-E", &format!("({hot} | binary(=s23_time_clauses) | {cold}) & ((test(/a/)) | (test(/b/)))"), "--", "--nocapture"])));
        for p in [&["-p", "niji"][..], &["--package=niji"], &["-pniji"]] {
            let mut a = v(p);
            a.extend(v(&["--test", "hot_text_products"]));
            let e = resolve_test_args(&a).unwrap_err();
            assert!(e.contains("area binary `image`") && e.contains("-p niji-products"), "{p:?}: {e}");
        }
        assert!(resolve_test_args(&v(&["--test"])).is_err());
    }

    #[test]
    fn binary_ids_and_test_names_map_back_to_their_sets() {
        // no spec clause: test tooling (PRODUCTS-AREA-BINARIES).
        assert_eq!(set_of_test(PACKAGE, "text", "getopt_products::getopt_equals_the_reference"), Some((PACKAGE.to_string(), "getopt_products".to_string())));
        assert_eq!(set_of_test(PACKAGE, "text", "nothing_here::x"), None);
        assert_eq!(set_of_test("niji", "aio_products", "aio_equals_the_reference"), Some(("niji".to_string(), "aio_products".to_string())));
    }

    #[test]
    fn the_nextest_config_names_live_test_binaries_and_area_modules() {
        // no spec clause: test tooling (PRODUCTS-AREA-BINARIES). A term naming a moved or renamed target matches
        // nothing and nextest accepts it, so a group, priority or thread override would silently stop applying.
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().map(std::path::Path::to_path_buf).unwrap_or_default();
        let config = std::fs::read_to_string(root.join(".config/nextest.toml")).unwrap();
        let mut crates: Vec<_> = std::fs::read_dir(root.join("crates")).unwrap().flatten().map(|e| e.path().join("tests")).collect();
        crates.sort();
        let is_target = |t: &str| crates.iter().any(|d| d.join(format!("{t}.rs")).is_file() || d.join(t).join("main.rs").is_file());
        let upto = |s: &str, end: char| s.find(end).map_or(s, |i| &s[..i]).to_string();
        let area_id = format!("binary_id({PACKAGE}::");
        let mut bad = Vec::new();
        let mut checked = 0;
        for line in config.lines().filter(|l| !l.trim_start().starts_with('#')) {
            for (i, _) in line.match_indices("binary(=") {
                let t = upto(&line[i + "binary(=".len()..], ')');
                checked += 1;
                if area_of(&t).is_some() {
                    bad.push(format!("binary(={t}): a module of niji-products, selected as {}", nextest_term(PACKAGE, &t)));
                } else if !is_target(&t) {
                    bad.push(format!("binary(={t}): no crates/*/tests/{t}.rs target"));
                }
            }
            for (i, _) in line.match_indices(&area_id) {
                let a = upto(&line[i + area_id.len()..], ')');
                checked += 1;
                if !is_area(&a) {
                    bad.push(format!("{area_id}{a}): not an area of AREAS"));
                }
            }
            // A module named by a test term belongs to the area named last before it on the line.
            for pre in ["test(/^", "test(="] {
                for (i, _) in line.match_indices(pre) {
                    let m = upto(&line[i + pre.len()..], ':');
                    let Some(at) = line[..i].rfind(&area_id) else { continue };
                    let a = upto(&line[at + area_id.len()..], ')');
                    checked += 1;
                    if is_area(&a) && !modules_of(&a).contains(&m.as_str()) {
                        bad.push(format!("{area_id}{a}) & {pre}{m}::..: {m} is not a module of {a}"));
                    }
                }
            }
        }
        assert!(checked > 10, "only {checked} terms found in .config/nextest.toml");
        assert!(bad.is_empty(), ".config/nextest.toml names what is not there: {bad:#?}");
    }
}
