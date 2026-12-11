/// A `sudo` command that the tests below only inspect.
fn sudo() -> std::process::Command {
    // contain: probe(never spawned: the tests read its program, arguments and variables)
    std::process::Command::new("sudo")
}

/// ROOT-HARNESS-FOLLOWUP (no spec clause: measurement tooling): `bench_output` sends the private-/dev/shm route
/// (a `sudo` command, the root processes) through containment, and every other bench command runs as built.
#[test]
fn the_root_route_alone_runs_contained() {
    assert!(super::is_root_route(&sudo()));
    assert!(!super::is_root_route(&std::process::Command::new("target/niji/bench/cbench_netdb")));
    assert!(!super::is_root_route(&std::process::Command::new("setpriv")));
}

/// ROOT-HARNESS-FOLLOWUP (no spec clause: measurement tooling): the route's `CBENCH_*` variables pass `sudo` as
/// `env` arguments (sudo resets the environment), so a counted run of `cbench_netdb` prints its counters.
#[test]
fn root_route_carries_the_bench_variables_past_sudo() {
    let mut c = sudo();
    c.args(["-n", "unshare", "-m", "sh"]).env_clear().env("PATH", "/p").env("CBENCH_COUNTERS", "1").env("CBENCH_ROWS", "a,b");
    let n = super::past_sudo(&c);
    let args: Vec<String> = n.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
    assert_eq!(n.get_program(), "sudo");
    assert_eq!(args, ["-n", "env", "CBENCH_COUNTERS=1", "CBENCH_ROWS=a,b", "unshare", "-m", "sh"]);
    assert!(n.get_envs().any(|(k, v)| k == "PATH" && v == Some(std::ffi::OsStr::new("/p"))));
    let plain = super::past_sudo(sudo().args(["-n", "unshare"]).env_clear());
    assert_eq!(plain.get_args().map(|a| a.to_string_lossy().into_owned()).collect::<Vec<_>>(), ["-n", "unshare"]);
}

/// Ruling #5463 (no spec clause: measurement tooling): the v3 measurement build is traced whenever the host can
/// run v3 code, and the fallback says "UNGROUPED" in its line, never a silent ungrouped timing.
#[test]
fn v3_measurement_build_is_traced_unless_the_host_cannot_run_it() {
    assert_eq!(super::v3_layout(true).0, crate::hotlists::Layout::Traced);
    let (layout, why) = super::v3_layout(false);
    assert_eq!(layout, crate::hotlists::Layout::Ungrouped);
    assert!(why.starts_with("UNGROUPED:"), "{why}");
    assert!(super::v3_layout(true).1.starts_with("traced"));
}

// BENCH-TUNABLES: no spec clause (developer tooling). `--tunables` reaches the benchmark's environment and the
// caller's own GLIBC_TUNABLES does not.
#[test]
fn tunables_option_reaches_the_command_environment() {
    let env_of = |c: &std::process::Command| c.get_envs().find(|(k, _)| *k == "GLIBC_TUNABLES").and_then(|(_, v)| v.map(|v| v.to_string_lossy().into_owned()));
    let c = super::stress_command("cbench_opt", std::path::Path::new("/bin/true"), &[], Some("glibc.cpu.hwcaps=-AVX2"));
    assert_eq!(env_of(&c).as_deref(), Some("glibc.cpu.hwcaps=-AVX2"));
}

// D-X.39: no spec clause (developer tooling). The caller's own GLIBC_TUNABLES is the bench's value when
// `--tunables` is absent (it used to be dropped, so a forced level silently measured the default one); the
// option wins only when it agrees; empty means unset; a conflict or a non-UTF-8 value is an error.
#[test]
fn caller_glibc_tunables_is_honoured_or_refused() {
    use std::ffi::OsString;
    use std::os::unix::ffi::OsStringExt;
    let v = "glibc.cpu.hwcaps=-AVX2".to_string();
    assert_eq!(super::resolve_tunables(None, Some(OsString::from(&v))), Ok(Some(v.clone())));
    assert_eq!(super::resolve_tunables(Some(v.clone()), None), Ok(Some(v.clone())));
    assert_eq!(super::resolve_tunables(Some(v.clone()), Some(OsString::from(&v))), Ok(Some(v.clone())));
    assert_eq!(super::resolve_tunables(None, Some(OsString::new())), Ok(None));
    assert_eq!(super::resolve_tunables(None, None), Ok(None));
    let e = super::resolve_tunables(Some(v.clone()), Some(OsString::from("glibc.cpu.hwcaps=-FMA"))).unwrap_err();
    assert!(e.contains("differ") && e.contains("-FMA") && e.contains("-AVX2"), "{e}");
    assert!(super::resolve_tunables(None, Some(OsString::from_vec(vec![0xff]))).unwrap_err().contains("UTF-8"));
}

// D-X.39: no spec clause (developer tooling). The name-service benches' private-/dev/shm route (sudo, which
// resets the environment) carries the value as an argument of its script, so it reaches the benchmark there too.
#[test]
fn private_shm_route_carries_the_tunables_value() {
    let c = super::private_shm(std::path::Path::new("/bin/true"), Some("glibc.cpu.hwcaps=-AVX2"));
    let args: Vec<String> = c.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
    if c.get_program() == "sudo" {
        let script = args.iter().find(|a| a.contains("setpriv")).expect("the sh -c script");
        assert!(script.contains("T=$5") && script.contains("${T:+GLIBC_TUNABLES=\"$T\"}"), "{script}");
        assert_eq!(args.iter().rev().nth(1).map(String::as_str), Some("glibc.cpu.hwcaps=-AVX2"), "{args:?}");
    } else {
        println!("SKIP private_shm script: sudo -n or setpriv absent here, the plain route inherits the env set by stress_command_in");
    }
}

use super::*;

// XTASK-BENCH-NAMES: no spec clause (developer tooling). An unknown name fails at once, naming itself and the
// valid benches, before any build; a valid name passes.
#[test]
fn compare_rejects_unknown_bench_name_listing_valid_ones() {
    let valid = vec!["cbench_libm".to_string(), "cbench_opt".to_string()];
    let d = Path::new("/t/bench/c");
    let e = check_bench_names(&["exp".to_string()], &valid, d).unwrap_err();
    assert!(e.contains("`exp`") && e.contains("cbench_libm, cbench_opt") && e.contains("--only") && e.contains("/t/bench/c"), "{e}");
    assert!(check_bench_names(&["cbench_libm".to_string()], &valid, d).is_ok());
    // XTASK-BENCH-COMPARE-STAGED: no names found says where it looked, never an empty list
    let e = check_bench_names(&["cbench_opt".to_string()], &[], d).unwrap_err();
    assert!(e.contains("/t/bench/c holds no *.c file") && !e.contains("Valid names"), "{e}");
    // the real tree: nothing is built by the check, and the shipped benches are found
    let real_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../bench/c");
    let real = c_bench_names(&real_dir);
    assert!(real.iter().any(|n| n == "cbench_libm"), "{real:?}");
    assert!(check_bench_names(&["cbench_libm".to_string()], &real, &real_dir).is_ok());
    assert!(check_bench_names(&["exp".to_string()], &real, &real_dir).is_err());
}

// TEST-BENCH-TUNABLES-LEAK: no spec clause (developer tooling). Tests build commands with an explicit
// `tunables` argument (None here) and never read or set the process-global `TUNABLES`, so no test order
// or parallel run changes what another test sees.
fn hermetic_stress(name: &str, exe: &Path, stress: &[String]) -> Command {
    stress_command(name, exe, stress, None)
}

fn hermetic_stress_in(dir: &Path, name: &str, exe: &Path, stress: &[String]) -> Command {
    stress_command_in(dir, name, exe, stress, None)
}

const CPUINFO: &str = "processor\t: 0\nvendor_id\t: GenuineIntel\nmodel name\t: Intel(R) Xeon(R) CPU E5-2697 v3 @ 2.60GHz\nmodel name\t: other\n";

#[test]
fn staleness_ignores_integration_tests() {
    let root = std::env::temp_dir().join(format!("xtask-newest-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let (src, tests) = (root.join("c/src"), root.join("c/tests"));
    fs::create_dir_all(&src).unwrap();
    fs::create_dir_all(&tests).unwrap();
    let old = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000_000);
    let lib = src.join("lib.rs");
    fs::write(&lib, "").unwrap();
    fs::File::options().write(true).open(&lib).unwrap().set_modified(old).unwrap();
    fs::write(tests.join("t.rs"), "").unwrap();
    assert_eq!(newest_below(&root, &["rs"]), Some(old), "a newer file under tests/ must not count");
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn counted_benches_follow_the_whole_table_not_the_selected_rows() {
    let table = "cbench_fstree\tstat_x\tratio_host\t1.5\ncbench_fstree\tmkstemp_unlink_close\tmax_ns\t150000\ncbench_aio\taio_x\tmax_ns\t9\nstrlen\ts\tratio_host\t1\n";
    let all: Vec<Vec<&str>> = table.lines().map(|l| l.split('\t').collect()).collect();
    let cap = host_capable_benches(&all);
    // `--rows cbench_fstree/mkstemp_unlink_close` keeps only the max_ns row: the bench is still counted.
    let sel: std::collections::BTreeSet<(String, String)> = [("cbench_fstree".to_string(), "mkstemp_unlink_close".to_string())].into();
    let kept: Vec<&Vec<&str>> = all.iter().filter(|x| sel.contains(&(x[0].to_string(), x[1].to_string()))).collect();
    let benches: Vec<&str> = kept.iter().map(|r| r[0]).collect();
    assert_eq!(counted_benches(&benches, &cap), ["cbench_fstree"]);
    // A max_ns-only C bench and a Rust bench have no host build: not counted (check_counted names the filter).
    assert!(counted_benches(&["cbench_aio", "strlen", "cbench_fstree", "cbench_fstree"], &cap) == ["cbench_fstree"]);
    let f = filter_desc(None, Some(&sel), None);
    assert_eq!(f, "--rows cbench_fstree/mkstemp_unlink_close");
    let e = check_counted(0, &f).unwrap_err();
    assert!(e.contains("empty") && e.contains("--rows cbench_fstree/mkstemp_unlink_close"), "{e}");
    assert_eq!(check_counted(1, &f), Ok(()));
    assert_eq!(filter_desc(Some(&["cbench_fstree".to_string()]), None, None), "--only cbench_fstree");
    assert_eq!(filter_desc(None, None, None), "the full bench");
}

#[test]
fn counters_lines_parse_and_others_are_ignored() {
    let m = parse_counters(b"ctr	strlen_16	12.5	4.000	0.0010	-1.0000	12.000
not a line
ctr	short	1
");
    assert_eq!(m.len(), 1);
    assert_eq!(m["strlen_16"], [12.5, 4.0, 0.001, -1.0, 12.0, -1.0]);
    let m = parse_counters(b"ctr	r	1	2	3	4	5	6.5
");
    assert_eq!(m["r"], [1.0, 2.0, 3.0, 4.0, 5.0, 6.5], "the uops field is the eighth");
}

#[test]
fn instr_cells_show_both_sides_and_the_ratio() {
    let l = [30.0, 1.0, 0.0, 0.0, 0.0, -1.0];
    let g = [24.0, 1.0, 0.0, 0.0, 0.0, -1.0];
    assert_eq!(instr_cells(Some(&l), Some(&g)), "30.0 | 24.0 | 1.25");
    assert_eq!(instr_cells(Some(&l), None), "30.0 | - | -");
    assert_eq!(instr_cells(None, Some(&[-1.0, 0.0, 0.0, 0.0, 0.0, -1.0])), "- | - | -");
}

#[test]
fn cpu_model_is_the_first_model_name() {
    assert_eq!(cpu_model_of(CPUINFO).as_deref(), Some("Intel(R) Xeon(R) CPU E5-2697 v3 @ 2.60GHz"));
    assert_eq!(cpu_model_of("processor\t: 0\n"), None);
    assert_eq!(cpu_model_of("model name\t: \n"), None);
}

const LIMITS: &str = "# comment\n\nCPU A\tb1\tr1\t1.5\tgate\twhy a\nCPU B\tb1\tr1\t2.5\tknown_regression\twhy b\nCPU A\tb1\tr2\t3\tgate\t\n";

#[test]
fn limits_are_keyed_by_cpu_model() {
    let l = parse_limits(LIMITS).unwrap();
    assert_eq!(l.len(), 3);
    assert_eq!(limit_for(&l, "CPU A", "b1", "r1").map(|x| x.limit), Some(1.5));
    assert_eq!(limit_for(&l, "CPU B", "b1", "r1").map(|x| (x.limit, x.status)), Some((2.5, Status::KnownRegression)));
    // A different CPU, a different row or a different benchmark has no limit.
    assert!(limit_for(&l, "CPU C", "b1", "r1").is_none());
    assert!(limit_for(&l, "CPU B", "b1", "r2").is_none());
    assert!(limit_for(&l, "CPU A", "b2", "r1").is_none());
    // The host name plays no part: only the exact CPU string matches.
    assert!(limit_for(&l, "cpu a", "b1", "r1").is_none());
}

/// no spec clause (tooling, BUILD-REPRODUCIBLE-PATHS #7550): a limited row whose count moved over the counted runs
/// by more than max(2 instructions, 2%) fails as COUNT-SPREAD; a move within it, an unlimited or unselected row,
/// and another CPU's limit do not.
#[test]
fn count_spread_fails_a_limited_row_that_moves_beyond_its_tolerance() {
    let lim = parse_instr_limits("*\tb1\tsmall\t20\n*\tb1\tbig\t1000\nCPU A\tb1\tcpu\t50\n*\tb1\tunsel\t20\n").unwrap();
    let sel: std::collections::BTreeSet<(String, String)> = [("b1", "small"), ("b1", "big"), ("b1", "cpu")].iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
    let k = |r: &str| ("b1".to_string(), r.to_string());
    let mut r = BTreeMap::new();
    // 16 to 18: 2 instructions, the floor of the tolerance: deterministic enough.
    r.insert(k("small"), (16.0, 18.0));
    // 900 to 917.9: within 2% (18); the unselected row and the unlimited one move far, unchecked.
    r.insert(k("big"), (900.0, 917.9));
    r.insert(k("unsel"), (10.0, 90.0));
    r.insert(k("free"), (10.0, 90.0));
    r.insert(k("cpu"), (40.0, 43.0));
    assert!(check_count_spread(&lim, "CPU B", &r, &sel).is_empty());
    let f = check_count_spread(&lim, "CPU A", &r, &sel);
    assert!(f.len() == 1 && f[0].starts_with("b1/cpu") && f[0].contains("COUNT-SPREAD"), "{f:?}");
    // the strstr shape measured with address randomisation on: 71 or 135 per call
    r.insert(k("small"), (71.0, 135.0));
    r.insert(k("big"), (900.0, 918.1));
    assert_eq!(check_count_spread(&lim, "CPU B", &r, &sel).len(), 2);
}

#[test]
fn instruction_limits_fail_over_limit_and_missing_rows_only() {
    let lim = parse_instr_limits("# c\n\nCPU A\tb1\tr1\t20\twhy\n*\tb1\tr2\t30\n*\tb2\tr3\t5\n").unwrap();
    let sel: std::collections::BTreeSet<(String, String)> = [("b1", "r1"), ("b1", "r2"), ("b2", "r3")].iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
    let mut m = BTreeMap::new();
    m.insert(("b1".to_string(), "r1".to_string()), 20.0);
    m.insert(("b1".to_string(), "r2".to_string()), 31.0);
    let f = check_instr_limits(&lim, "CPU A", &m, &sel, &["b1"]);
    assert_eq!(f.len(), 1, "{f:?}");
    assert!(f[0].starts_with("b1/r2") && f[0].contains("INSTR-REGRESS"));
    // another CPU: the CPU-specific line does not apply; b2 was not counted; a row with no value fails
    assert!(check_instr_limits(&lim, "CPU B", &BTreeMap::new(), &sel, &["b1"]).iter().all(|x| x.starts_with("b1/r2") && x.contains("no counted")));
    assert_eq!(check_instr_limits(&lim, "CPU A", &BTreeMap::new(), &sel, &["b1", "b2"]).len(), 3);
    assert!(parse_instr_limits("*\tb\tr\tx\n").is_err() && parse_instr_limits("*\tb\tr\n").is_err());
}

/// CI-INSTR-COUNTED-PATH (no spec clause: measurement tooling): a counted run is checked the same way with and
/// without `--counters-only`: an over-limit libniji count fails as INSTR-REGRESS, a limited row without a count
/// fails, an empty table fails when counters were asked for. `--counters-only` also repeat-tests (COUNT-SPREAD)
/// every counted limited row, a timed run the selected ones only.
#[test]
fn a_counted_only_run_checks_the_instruction_limits() {
    let lim = parse_instr_limits("*\tcbench_hot\tfast\t100\n*\tcbench_hot\tnobudget\t50\n").unwrap();
    let key = |r: &str| ("cbench_hot".to_string(), r.to_string());
    let sel: std::collections::BTreeSet<(String, String)> = [key("fast")].into_iter().collect();
    let mut c = Counted { rows: 2, instr: BTreeMap::new(), instr_range: BTreeMap::new(), cyc: BTreeMap::new() };
    c.instr.insert(key("fast"), 99.0);
    c.instr_range.insert(key("fast"), (99.0, 99.5));
    // a limited row without a budgets.tsv row, whose count moved 10 to 40 over the counted runs
    c.instr.insert(key("nobudget"), 20.0);
    c.instr_range.insert(key("nobudget"), (10.0, 40.0));
    let check = |c: &Counted, counters_only: bool, filter: Option<&str>| counted_failures(c, &CountCheck { limits: &lim, cpu: "X", selected: &sel, counted: &["cbench_hot"], filter, counters_only });
    for counters_only in [false, true] {
        let v = check(&c, counters_only, Some("--only cbench_hot"));
        assert_eq!(v.limited, 1);
        assert_eq!(v.failures.len(), usize::from(counters_only), "{:?}", v.failures);
        assert!(v.failures.iter().all(|f| f.starts_with("cbench_hot/nobudget") && f.contains("COUNT-SPREAD")), "{:?}", v.failures);
        assert_eq!((v.spread, v.spread_rows), (usize::from(counters_only), 1 + usize::from(counters_only)));
    }
    c.instr_range.insert(key("nobudget"), (20.0, 20.1));
    c.instr.insert(key("fast"), 101.0);
    for counters_only in [false, true] {
        let v = check(&c, counters_only, None);
        assert!(v.failures.len() == 1 && v.failures[0].starts_with("cbench_hot/fast: 101.0 instructions per call exceed the limit 100") && v.failures[0].contains("INSTR-REGRESS"), "{:?}", v.failures);
    }
    c.instr.remove(&key("fast"));
    assert!(check(&c, true, None).failures.iter().any(|f| f.contains("no counted instruction value")));
    c.instr.insert(key("fast"), 99.0);
    c.rows = 0;
    assert!(check(&c, true, None).failures.is_empty());
    assert!(check(&c, true, Some("--only cbench_hot")).failures.iter().any(|f| f.contains("counters table is empty for --only cbench_hot")));
}

/// CI-INSTR-COUNTED-PATH (no spec clause: measurement tooling): a plain run times every selected bench;
/// `--counters-only` none, or the `--time-only` ones alone; a name that is not a selected bench is an error, never
/// a run that silently times nothing.
#[test]
fn time_only_times_the_named_benches_alone() {
    let b = ["cbench_memref", "cbench_hot", "cbench_startup"];
    assert_eq!(timed_benches(&b, false, None).unwrap(), b);
    assert_eq!(timed_benches(&b, false, Some(&["cbench_hot".to_string()])).unwrap(), b);
    assert!(timed_benches(&b, true, None).unwrap().is_empty());
    assert_eq!(timed_benches(&b, true, Some(&["cbench_startup".to_string()])).unwrap(), ["cbench_startup"]);
    assert_eq!(timed_benches(&b, true, Some(&["cbench_startup".to_string(), "cbench_memref".to_string()])).unwrap(), ["cbench_memref", "cbench_startup"]);
    assert!(timed_benches(&b, true, Some(&["cbench_startp".to_string()])).unwrap_err().contains("`cbench_startp` is not a selected bench"));
}

/// CI-INSTR-COUNTED-PATH (no spec clause: measurement tooling): the rows of a timed bench are judged as before (a
/// start-up `max_ns` row over its bound fails; a timed row without a value is `not measured`); the rows of a bench
/// that got no timing round are counted as untimed and not judged.
#[test]
fn a_timed_start_up_row_over_its_bound_fails_and_untimed_rows_are_not_judged() {
    let rows: Vec<Vec<&str>> = vec![vec!["cbench_startup", "spawn_bin_true", "max_ns", "5000000"], vec!["cbench_hot", "malloc_16", "ratio_host", "1.1"]];
    let host = HostLimits { limits: &[], cpu: "X", cycle_cpu: false };
    let key = ("cbench_startup".to_string(), "spawn_bin_true".to_string());
    let mut nr: Rounds = BTreeMap::new();
    nr.insert(key.clone(), vec![800_000.0]);
    let j = judge_rows(&rows, &["cbench_startup"], &nr, &BTreeMap::new(), &host).unwrap();
    assert!(j.failures.is_empty() && j.known.is_empty(), "{:?}", j.failures);
    assert_eq!((j.timed_rows, j.untimed_rows, j.ratio_rows), (1, 1, 0));
    nr.insert(key, vec![5_000_001.0]);
    let j = judge_rows(&rows, &["cbench_startup"], &nr, &BTreeMap::new(), &host).unwrap();
    assert_eq!(j.failures, ["cbench_startup/spawn_bin_true: 5000001.00 ns exceeds 5000000 ns"]);
    assert!(judge_rows(&rows, &["cbench_startup", "cbench_hot"], &nr, &BTreeMap::new(), &host).unwrap_err().contains("cbench_hot/malloc_16: not measured"));
    let j = judge_rows(&rows, &[], &nr, &BTreeMap::new(), &host).unwrap();
    assert!(j.failures.is_empty() && (j.timed_rows, j.untimed_rows) == (0, 2));
}

/// CI-INSTR-COUNTED-PATH (no spec clause: measurement tooling): a fully timed run's success line is unchanged; a
/// partly timed one names its timed rows, instruction limits and untimed rows, and both match the CI instr check's
/// success pattern `^bench: all .* budgets met`.
#[test]
fn the_success_line_names_what_a_partly_timed_run_checked() {
    let b = ["cbench_memref", "cbench_hot", "cbench_startup"];
    assert_eq!(met_line(&b, &b, 10, 0, 5, false), "bench: all 10 budgets met");
    let l = met_line(&b, &["cbench_startup"], 12, 137, 112, true);
    assert!(l.starts_with("bench: all ") && l.contains(" budgets met"), "{l}");
    assert!(l.contains("12 timed rows (cbench_startup), 112 instruction limits; 137 rows of cbench_memref, cbench_hot not timed") && l.ends_with("not a merge bench)"), "{l}");
    assert!(met_line(&b, &[], 0, 149, 1, false).contains("0 timed rows (no bench timed)"));
}

#[test]
fn bad_limit_lines_are_errors() {
    assert!(parse_limits("CPU\tb\tr\t1.0\tgate\n").is_err());
    assert!(parse_limits("CPU\tb\tr\tx\tgate\twhy\n").is_err());
    assert!(parse_limits("CPU\tb\tr\t1.0\tmaybe\twhy\n").is_err());
}

#[test]
fn c_benchmarks_see_only_the_fixed_environment() {
    // BENCH-FIXED-ENV: whatever the calling job's environment holds (this test runs under cargo, so it holds
    // CARGO_* and build-tree paths), the benchmark process gets exactly the fixed list.
    let out = hermetic_stress("cbench_env_probe", Path::new("/usr/bin/env"), &[]).output().expect("run env");
    let mut got: Vec<String> = String::from_utf8_lossy(&out.stdout).lines().map(str::to_string).collect();
    got.sort();
    assert_eq!(got, ["HOME=/home/cbench", "PATH=/usr/local/bin:/usr/bin:/bin"]);
}

#[test]
fn stress_profiles_build_the_documented_environment() {
    // STRESS-ENV-AUDIT: `env` adds 2,000 variables that sort before the fixed names, `path` makes PATH 200
    // directories with the real ones last, `fds` leaves 10,000 descriptors open.
    let sel = |p: &[&str]| p.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let out = hermetic_stress("cbench_env_probe", Path::new("/usr/bin/env"), &sel(&["env", "path"])).output().expect("run env");
    let lines: Vec<String> = String::from_utf8_lossy(&out.stdout).lines().map(str::to_string).collect();
    assert_eq!(lines.len(), STRESS_VARS + 2);
    assert!(lines[0].starts_with("AAA_STRESS_0000=") && lines[0].len() == 132);
    let path = lines.iter().find_map(|l| l.strip_prefix("PATH=")).expect("PATH");
    assert_eq!(path.split(':').count(), STRESS_PATH_DIRS);
    assert!(path.ends_with(":/usr/local/bin:/usr/bin:/bin"));
    assert!(lines.iter().any(|l| l == "HOME=/home/cbench"));
    let out = hermetic_stress("cbench_fd_probe", Path::new("/bin/sh"), &sel(&["fds"])).args(["-c", "ls /proc/self/fd | wc -l"]).output().expect("run sh");
    let n: usize = String::from_utf8_lossy(&out.stdout).trim().parse().expect("fd count");
    // 0-2, the 10,000 stress descriptors, and the one `ls` reads /proc/self/fd through.
    assert!(n >= STRESS_FDS + 3, "{n} descriptors");
    // The bash that opens them passes on the fixed environment only (no PWD, SHLVL or _).
    let out = hermetic_stress("cbench_fd_probe", Path::new("/usr/bin/env"), &sel(&["fds"])).output().expect("run env");
    let mut got: Vec<String> = String::from_utf8_lossy(&out.stdout).lines().map(str::to_string).collect();
    got.sort();
    assert_eq!(got, ["HOME=/home/cbench", "PATH=/usr/local/bin:/usr/bin:/bin"]);
}

#[test]
fn stress_profiles_names_deep_threads() {
    // STRESS-ENV-AUDIT-2: `deep` and `threads` are one variable each for the C side to act on.
    let sel = |p: &[&str]| p.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let out = hermetic_stress("cbench_fstree", Path::new("/usr/bin/env"), &sel(&["deep", "threads"])).output().expect("run env");
    let mut got: Vec<String> = String::from_utf8_lossy(&out.stdout).lines().map(str::to_string).collect();
    got.sort();
    assert_eq!(got, ["CBENCH_STRESS_DEPTH=64", "CBENCH_STRESS_THREADS=64", "HOME=/home/cbench", "PATH=/usr/local/bin:/usr/bin:/bin"]);
    // `names`: 50,000 entries appended after the host's own, root keeps its place.
    let dir = std::env::temp_dir().join(format!("niji-stress-names-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    prepare_stress(&dir, &sel(&["names"])).expect("names files");
    let pw = fs::read_to_string(dir.join("passwd")).expect("passwd");
    let host = fs::read_to_string("/etc/passwd").expect("/etc/passwd");
    assert!(pw.starts_with(&host) && pw.lines().count() == host.lines().count() + STRESS_NAMES);
    assert!(pw.ends_with("stress49999:x:249999:249999:Stress user 49999:/home/stress49999:/bin/sh\n"));
    let gr = fs::read_to_string(dir.join("group")).expect("group");
    assert!(gr.ends_with("stressg49999:x:249999:stress49999,stress00000\n"), "{}", &gr[gr.len() - 80..]);
    // The namespace route, where unprivileged user namespaces are allowed: the benchmark runs as the
    // caller and sees the generated files and its own /dev/shm.
    if !Command::new("unshare").args(["-r", "-m", "true"]).status().is_ok_and(|s| s.success()) {
        eprintln!("stress_profiles_names_deep_threads: unprivileged user namespaces unavailable here; namespace route NOT TESTED");
    } else {
        let out = hermetic_stress_in(&dir, "cbench_netdb", Path::new("/bin/sh"), &sel(&["names"])).args(["-c", "id -u; id -g; tail -n 1 /etc/passwd; tail -n 1 /etc/group; ls -A /dev/shm | wc -l"]).output().expect("run sh");
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        let lines: Vec<&str> = text.lines().collect();
        assert!(out.status.success(), "{text} {}", String::from_utf8_lossy(&out.stderr));
        assert_eq!(&lines[..5], [own_id("-u").as_str(), own_id("-g").as_str(), "stress49999:x:249999:249999:Stress user 49999:/home/stress49999:/bin/sh", "stressg49999:x:249999:stress49999,stress00000", "0"]);
        // The environment the benchmark gets (a probe shell would add its own PWD, so `env` is the program).
        let out = hermetic_stress_in(&dir, "cbench_netdb", Path::new("/usr/bin/env"), &sel(&["names"])).output().expect("run env");
        let mut lines: Vec<String> = String::from_utf8_lossy(&out.stdout).lines().map(str::to_string).collect();
        lines.sort();
        assert_eq!(lines, ["CBENCH_STRESS_GROUP=stressg49999", "CBENCH_STRESS_USER=stress49999", "HOME=/home/cbench", "PATH=/usr/local/bin:/usr/bin:/bin"]);
    }
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_ratio_to_base_without_a_budget_line_is_run_with_its_row() {
    // The base `outx` is an output row with no budget line: it must still reach CBENCH_ROWS.
    let rows = [vec!["cbench_a", "r", "ratio_to", "2xout"], vec!["cbench_a", "other", "max_ns", "5"]];
    let mut per: BTreeMap<String, (usize, Vec<String>)> = BTreeMap::new();
    per.insert("cbench_a".into(), (3, vec![])); // three rows in the binary
    let env = row_env(&mut per, &rows[..1]);
    assert_eq!(env.get("cbench_a").map(String::as_str), Some("r,out"));
}

// BENCH-COMPARE-LIBC: no spec clause (developer tooling). The libniji dynamic build links libniji's
// libc.so.6 (libm.so.6 for the libm bench), never an archive or the host's start files, under libniji's own
// loader, and finds its libraries through RUNPATH alone (the fixed environment has no LD_LIBRARY_PATH).
#[test]
fn niji_dynamic_build_links_libniji_libc_so_under_its_loader() {
    let root = Path::new("/r");
    for name in ["cbench_opt", "cbench_time"] {
        let (cmd, exe) = c_build_command(root, name, Build::NijiDynamic);
        let a: Vec<String> = cmd.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
        assert_eq!(exe, root.join(format!("target/niji/bench/{name}.niji-dynamic")));
        assert_eq!(a.last().map(String::as_str), Some(exe.to_str().unwrap()), "{a:?}");
        for want in ["-nostdlib", "-Wl,--dynamic-linker=/r/target/niji/ld-linux-x86-64.so.2", "/r/target/niji/niji-crt1.o", "/r/target/niji/niji-crti.o", "/r/target/niji/niji-crtn.o", "/r/target/niji/bench/libc-by-path.so"] {
            assert!(a.iter().any(|x| x == want), "{name}: {want} missing from {a:?}");
        }
        assert!(a.iter().any(|x| x.ends_with("crtbeginS.o")) && a.iter().any(|x| x.ends_with("crtendS.o")), "{name}: __dso_handle: {a:?}");
        assert!(!a.iter().any(|x| x == "-static" || x.contains("rpath") || x.ends_with("/libc.so.6") || x.ends_with(".a") && !x.ends_with("libc_nonshared.a")), "{name}: {a:?}");
    }
    // the libm bench has no dynamic build (its libm.so.6 needs libc.so.6 by soname): a stated reason, no link
    {
        let _run = RUN_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let tmp = std::env::temp_dir().join(format!("xtask-niji-dyn-libm-{}", std::process::id()));
        let e = c_build(&tmp, "cbench_libm", Build::NijiDynamic).unwrap_err();
        assert!(e.contains("D-27.16") && e.contains("no libniji dynamic build"), "{e}");
        let _ = fs::remove_dir_all(&tmp);
    }
    // MEASURE-LOADER-PROOF: the column is measured only under the products' loader. A host program stands in
    // (its interpreter is the host's loader): with the host loader as the tree's loader it is proved, with any
    // other object (here the program itself) it is refused, naming both build ids.
    {
        let _run = RUN_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let tmp = std::env::temp_dir().join(format!("xtask-loader-proof-{}", std::process::id()));
        let prog = Path::new("/bin/true");
        let host_ld = elf_interp(&fs::read(prog).unwrap()).expect("/bin/true is a dynamic program");
        fs::create_dir_all(tmp.join("validation")).unwrap();
        fs::create_dir_all(tmp.join("target/niji/bench")).unwrap();
        fs::copy(Path::new(env!("CARGO_MANIFEST_DIR")).join("../validation/loader_proof.c"), tmp.join("validation/loader_proof.c")).unwrap();
        let ld = tmp.join("target/niji/ld-linux-x86-64.so.2");
        fs::copy(&host_ld, &ld).unwrap();
        prove_loader(&tmp, prog).unwrap();
        fs::copy(prog, &ld).unwrap();
        let e = prove_loader(&tmp, prog).unwrap_err();
        assert!(e.contains("not measured, libniji's loader would not start it") && e.contains("FAIL: /bin/true is started by") && e.contains("(build id "), "{e}");
        let _ = fs::remove_dir_all(&tmp);
    }
    // every build has its own program; --no-build finds the same names
    let names: std::collections::BTreeSet<String> = [Build::Niji, Build::NijiV3, Build::NijiSorted, Build::NijiDynamic, Build::HostDynamic, Build::HostStatic].into_iter().map(|b| exe_name("x", b)).collect();
    assert_eq!(names.len(), 6, "{names:?}");
    // a staged tree unpacked elsewhere: the recorded interpreter is missing, so the column is left empty
    let elf = |interp: &str| {
        let mut b = vec![0u8; 256];
        b[..6].copy_from_slice(b"\x7fELF\x02\x01");
        b[0x20..0x28].copy_from_slice(&64u64.to_le_bytes());
        b[0x36..0x38].copy_from_slice(&56u16.to_le_bytes());
        b[0x38..0x3a].copy_from_slice(&2u16.to_le_bytes());
        b[64..68].copy_from_slice(&1u32.to_le_bytes());
        b[120..124].copy_from_slice(&3u32.to_le_bytes());
        b[128..136].copy_from_slice(&200u64.to_le_bytes());
        b[152..160].copy_from_slice(&40u64.to_le_bytes());
        b[200..200 + interp.len()].copy_from_slice(interp.as_bytes());
        b
    };
    assert_eq!(elf_interp(&elf("/nonexistent/ld.so")).as_deref(), Some("/nonexistent/ld.so"));
    assert_eq!(elf_interp(&elf("/x")[..150]), None, "truncated");
    assert_eq!(elf_interp(b"#!/bin/sh\n"), None);
    let dir = std::env::temp_dir().join(format!("xtask-niji-dyn-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let (gone, here) = (dir.join("gone"), dir.join("here"));
    fs::write(&gone, elf("/nonexistent/ld.so")).unwrap();
    fs::write(&here, elf("/")).unwrap();
    assert!(dynamic_unrunnable(&gone).is_some_and(|w| w.contains("/nonexistent/ld.so")));
    assert_eq!(dynamic_unrunnable(&here), None);
    let _ = fs::remove_dir_all(&dir);
}

// BENCH-COMPARE-LIBC: no spec clause (developer tooling). Each build's cell lands under its own heading, the
// dynamic ratio is libniji (dynamic) over glibc (dynamic), the TSV keeps its first eleven columns and appends the
// dynamic ones, and a missing build leaves its cells and ratio empty.
#[test]
fn compare_table_wires_the_libniji_dynamic_column() {
    let c = CompareCells { glibc_dyn: Some((10.0, 9.0, 11.0)), niji: Some((5.0, 4.0, 6.0)), niji_dyn: Some((12.0, 11.5, 13.0)), glibc_static: Some((8.0, 7.0, 9.0)) };
    for counters in [false, true] {
        let head = compare_table_head(counters);
        let cols: Vec<&str> = head.lines().next().unwrap().split(" | ").map(|s| s.trim_matches(|ch| ch == '|' || ch == ' ')).collect();
        let (l, g, d) = ([7.0, 0.0, 0.0, 0.0, 0.0, 0.0], [14.0, 0.0, 0.0, 0.0, 0.0, 0.0], [21.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
        let line = compare_table_line("r", &c, counters.then_some((Some(&l), Some(&g), Some(&d))));
        let cells: Vec<&str> = line.split(" | ").map(|s| s.trim_matches(|ch| ch == '|' || ch == ' ')).collect();
        assert_eq!(cols.len(), cells.len(), "{head}{line}");
        assert_eq!(head.lines().nth(1).unwrap().matches("|").count(), line.matches(" |").count() + 1, "{head}{line}");
        let at = |h: &str| cells[cols.iter().position(|x| *x == h).unwrap_or_else(|| panic!("no {h} in {cols:?}"))];
        assert_eq!(at("glibc (dynamic)"), "10.00 (9.00-11.00)");
        assert_eq!(at("libniji"), "5.00 (4.00-6.00)");
        assert_eq!(at("Ratio"), "0.50");
        assert_eq!(at("libniji (dynamic)"), "12.00 (11.50-13.00)");
        assert_eq!(at("Ratio (dynamic)"), "1.20");
        assert_eq!(at("glibc (static)"), "8.00 (7.00-9.00)");
        if counters {
            assert_eq!((at("instr/op libniji"), at("instr/op glibc"), at("instr ratio")), ("7.0", "14.0", "0.50"));
            assert_eq!((at("instr/op libniji (dynamic)"), at("instr ratio (dynamic)")), ("21.0", "1.50"));
        }
    }
    let hdr: Vec<&str> = COMPARE_TSV_HEADER.trim_end().split('\t').collect();
    assert_eq!(hdr[..11], ["row", "host_median", "host_min", "host_max", "niji_median", "niji_min", "niji_max", "ratio", "host_static_median", "host_static_min", "host_static_max"]);
    let tsv = compare_tsv_line("r", &c);
    let v: Vec<&str> = tsv.trim_end_matches('\n').split('\t').collect();
    assert_eq!(v.len(), hdr.len(), "{tsv}");
    let f = |h: &str| v[hdr.iter().position(|x| *x == h).unwrap()];
    assert_eq!((f("host_median"), f("niji_median"), f("ratio"), f("host_static_median")), ("10.00", "5.00", "0.50", "8.00"));
    assert_eq!((f("niji_dyn_median"), f("niji_dyn_min"), f("niji_dyn_max"), f("niji_dyn_ratio")), ("12.00", "11.50", "13.00", "1.20"));
    // no dynamic build (a --no-build tree from before it): empty cells, no ratio
    let none = CompareCells { niji_dyn: None, ..c };
    let v2 = compare_tsv_line("r", &none);
    let v2: Vec<&str> = v2.trim_end_matches('\n').split('\t').collect();
    assert_eq!(v2.len(), hdr.len());
    assert_eq!(v2[11..], ["", "", "", "-"]);
    assert!(compare_table_line("r", &none, None).contains("| 0.50 | - | - | 8.00"), "{}", compare_table_line("r", &none, None));
}

#[test]
fn compare_args_flags_anywhere_and_unknown_flag_is_an_error() {
    // no spec clause: xtask argument parsing
    let v = |a: &[&str]| parse_compare_args(&a.iter().map(|s| s.to_string()).collect::<Vec<_>>());
    let o = v(&["--counters", "--compare", "--runs", "3", "cbench_a", "--v3", "cbench_b"]).unwrap();
    assert_eq!((o.runs, o.counters, o.v3, o.names.clone()), (3, true, true, vec!["cbench_a".to_string(), "cbench_b".to_string()]));
    let o = v(&["--compare", "--no-build", "--tunables", "glibc.cpu.hwcaps=-AVX2"]).unwrap();
    assert!(o.no_build && o.names == ["cbench_opt"] && o.tunables.as_deref() == Some("glibc.cpu.hwcaps=-AVX2"));
    // XTASK-BENCH-ROWS-BASE: --rows is a compare option now; a bench it names must be compared
    assert!(v(&["--compare", "cbench_a", "--rows", "x/y"]).unwrap_err().contains("`x/y` names bench `x`"));
    assert!(v(&["--compare", "--no-archive"]).is_err());
    assert!(v(&["--compare", "--runs", "0"]).is_err() && v(&["--compare", "--tunables"]).is_err());
}

// XTASK-BENCH-ROWS-BASE: no spec clause (developer tooling). `--compare --rows`: unqualified items apply to every
// compared bench, `bench/row` items to that bench only; a bench with no item, an item naming a bench that is not
// compared, and an empty or missing list are errors.
#[test]
fn compare_rows_select_per_bench() {
    let v = |a: &[&str]| parse_compare_args(&a.iter().map(|s| s.to_string()).collect::<Vec<_>>());
    let o = v(&["--compare", "cbench_memref", "--rows", "memchr_16,memchr_16_mix"]).unwrap();
    assert_eq!(o.rows, ["memchr_16", "memchr_16_mix"]);
    let names = vec!["cbench_a".to_string(), "cbench_b".to_string()];
    let items: Vec<String> = ["x", "cbench_b/y", "z*"].iter().map(|s| s.to_string()).collect();
    assert_eq!(compare_row_patterns("cbench_a", &names, &items).unwrap(), ["x", "z*"]);
    assert_eq!(compare_row_patterns("cbench_b", &names, &items).unwrap(), ["x", "y", "z*"]);
    let only_b = vec!["cbench_b/y".to_string()];
    assert!(compare_row_patterns("cbench_a", &names, &only_b).unwrap_err().contains("no item selects a row of `cbench_a`"));
    assert!(v(&["--compare", "cbench_a", "cbench_b", "--rows", "cbench_b/y"]).unwrap_err().contains("cbench_a"));
    assert!(v(&["--compare", "cbench_a", "--rows"]).is_err());
    assert!(v(&["--compare", "cbench_a", "--rows", "--counters"]).is_err());
    assert!(v(&["--compare", "cbench_a", "--rows", ","]).unwrap_err().contains("at least one row"));
}

// XTASK-BENCH-ROWS-BASE: no spec clause (developer tooling). Globs resolve against the bench's own row list in its
// order; exact names pass through; a glob matching nothing and an unknown name are errors that list the rows.
#[test]
fn compare_rows_globs_and_unknown_rows() {
    let all: Vec<String> = ["memchr_16", "memchr_64", "memchr_16_mix", "strlen_16"].iter().map(|s| s.to_string()).collect();
    let p = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert_eq!(resolve_row_patterns("b", &p(&["memchr_16*"]), Some(&all)).unwrap(), ["memchr_16", "memchr_16_mix"]);
    assert_eq!(resolve_row_patterns("b", &p(&["strlen_16", "memchr_?4"]), Some(&all)).unwrap(), ["memchr_64", "strlen_16"]);
    assert_eq!(resolve_row_patterns("b", &p(&["memchr_16", "memchr_16"]), None).unwrap(), ["memchr_16"]);
    let e = resolve_row_patterns("b", &p(&["nope*"]), Some(&all)).unwrap_err();
    assert!(e.contains("`nope*` is not a row of b") && e.contains("memchr_16, memchr_64, memchr_16_mix, strlen_16"), "{e}");
    assert!(resolve_row_patterns("b", &p(&["x*"]), None).is_err());
    let e = unknown_rows_error("b", &p(&["a", "c"]), &all);
    assert!(e.contains("`a`, `c` are not a row of b"), "{e}");
    assert!(glob_match(b"*", b"") && glob_match(b"a*c", b"abbc") && !glob_match(b"a?c", b"ac") && !glob_match(b"abc", b"abcd"));
}

// XTASK-BENCH-ROWS-BASE: no spec clause (developer tooling). Both sides of a comparison get the same CBENCH_ROWS
// (one command builder for every build), no filter sets none, and a bench honouring CBENCH_ROWS prints only
// the selected rows while the unfiltered listing run sees every row.
#[test]
fn compare_rows_reach_both_builds_identically() {
    let env_of = |c: &Command| c.get_envs().find(|(k, _)| *k == "CBENCH_ROWS").and_then(|(_, v)| v.map(|v| v.to_string_lossy().into_owned()));
    let l = compare_command("cbench_rowtest", Path::new("/t/niji"), Some("memchr_16,memchr_16_mix"));
    let g = compare_command("cbench_rowtest", Path::new("/t/glibc_dyn"), Some("memchr_16,memchr_16_mix"));
    assert_eq!(env_of(&l).as_deref(), Some("memchr_16,memchr_16_mix"));
    assert_eq!(env_of(&l), env_of(&g));
    assert_eq!(env_of(&compare_command("cbench_rowtest", Path::new("/t/niji"), None)), None);
    let dir = std::env::temp_dir().join(format!("xtask-rows-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let exe = dir.join("fakebench");
    fs::write(&exe, "#!/bin/sh\nfor r in memchr_16 memchr_64 memchr_16_mix; do\n  case \",$CBENCH_ROWS,\" in *,$r,*|,,) printf '%s\\t1.5\\n' $r;; esac\ndone\n").unwrap();
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(&exe, fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(listed_rows("cbench_rowtest", &exe).unwrap(), ["memchr_16", "memchr_64", "memchr_16_mix"]);
    let out = compare_command("cbench_rowtest", &exe, Some("memchr_16_mix,memchr_16")).output().unwrap();
    let rows: Vec<String> = parse_rows("cbench_rowtest", &out.stdout).unwrap().into_iter().map(|(r, _)| r).collect();
    assert_eq!(rows, ["memchr_16", "memchr_16_mix"]);
    let _ = fs::remove_dir_all(&dir);
}

// XTASK-BENCH-ROWS-BASE: no spec clause (developer tooling). The base tree's run is the same command without
// `--base`, staging to the base tarball.
#[test]
fn base_run_forwards_the_command_without_base() {
    let a: Vec<String> = ["--stage", "s.tar", "--only", "cbench_memref", "--base", "origin/next"].iter().map(|s| s.to_string()).collect();
    assert_eq!(base_args(&a, Path::new("/w/s.base.tar")), ["--stage", "/w/s.base.tar", "--only", "cbench_memref"]);
}

#[test]
fn compare_takes_only_as_a_name_list_and_rejects_dash_names() {
    // no spec clause: xtask argument parsing
    assert_eq!(only_list(Some("cbench_a,cbench_b")).unwrap(), vec!["cbench_a", "cbench_b"]);
    assert!(only_list(None).is_err() && only_list(Some(",")).is_err());
    assert!(only_list(Some("--runs")).is_err());
    assert_eq!(positional_name("cbench_opt").unwrap(), "cbench_opt");
    let err = positional_name("--only").unwrap_err();
    assert!(err.contains("--only") && err.contains("positional"), "{err}");
}

#[test]
fn only_keeps_the_rows_of_the_named_benchmarks() {
    let rows = vec![vec!["cbench_a", "x", "max_ns", "5"], vec!["bench_b", "y", "max_ns", "5"], vec!["cbench_a", "z", "ratio_to", "2xx"]];
    let kept = select_only(rows.clone(), &["cbench_a".to_string()]).unwrap();
    assert_eq!(kept.len(), 2);
    assert!(kept.iter().all(|r| r[0] == "cbench_a"));
    assert_eq!(select_only(rows.clone(), &["bench_b".into(), "cbench_a".into()]).unwrap().len(), 3);
    let err = select_only(rows.clone(), &["cbench_typo".to_string()]).unwrap_err();
    assert!(err.contains("cbench_typo") && err.contains("known: cbench_a, bench_b"), "{err}");
    assert!(select_only(rows, &[]).is_err());
}

#[test]
fn settle_default_and_override() {
    assert_eq!(settle_secs(None), 12);
    assert_eq!(settle_secs(Some("0")), 0);
    assert_eq!(settle_secs(Some(" 20 ")), 20);
    assert_eq!(settle_secs(Some("junk")), 12);
}

#[test]
fn the_yield_hook_is_a_no_op_unless_the_command_exits_10() {
    // TOOLS-9: unset/empty = no-op; exit 10 = yielded; every other status = not a yield (never fatal).
    assert!(!yield_point(None));
    assert!(!yield_point(Some("  ")));
    assert!(!yield_point(Some("exit 0")));
    assert!(!yield_point(Some("exit 1")));
    assert!(!yield_point(Some("exit 11")));
    assert!(yield_point(Some("exit 10")));
}

#[test]
fn measure_header_is_the_47_column_table_schema() {
    let h = measure_header();
    assert_eq!(h.trim_end().split('\t').count(), 47);
    let table = fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../bench/parity-measure.tsv")).unwrap();
    assert_eq!(table.lines().next().unwrap(), h.trim_end());
}

#[test]
fn flush_measure_keeps_the_benches_finished_so_far() {
    let dir = std::env::temp_dir().join(format!("xtask-flush-measure-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let mut m = String::from("bench\trow\n");
    m.push_str("a\tr1\n");
    let p = flush_measure(&dir, &m).unwrap();
    assert_eq!(fs::read_to_string(&p).unwrap(), "bench\trow\na\tr1\n");
    m.push_str("b\tr2\n");
    flush_measure(&dir, &m).unwrap();
    assert_eq!(fs::read_to_string(&p).unwrap(), "bench\trow\na\tr1\nb\tr2\n");
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn no_build_refuses_a_missing_or_stale_program() {
    let dir = std::env::temp_dir().join(format!("xtask-bench-fresh-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let exe = dir.join("prog");
    let now = std::time::SystemTime::now();
    assert!(require_fresh(&exe, Some(now), "t").unwrap_err().contains("missing"));
    fs::write(&exe, b"x").unwrap();
    assert!(require_fresh(&exe, Some(now + std::time::Duration::from_secs(60)), "t").unwrap_err().contains("older"));
    assert!(require_fresh(&exe, Some(now - std::time::Duration::from_secs(60)), "t").is_ok());
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn adaptive_rule_settles_only_when_no_line_can_be_crossed() {
    // Ratio about 0.5, limit 1.2: whatever rounds 4 and 5 add, below parity and the limit.
    assert!(row_settled(&[5.0, 5.2, 5.1], &[10.0, 10.1, 10.0], Some(1.2), true));
    // Clearly above the limit: also settled (the verdict cannot change).
    assert!(row_settled(&[15.0, 15.2, 15.1], &[10.0, 10.1, 10.0], Some(1.2), true));
    // The interval [lmin/hmax, lmax/hmin] straddles parity: unsettled.
    assert!(!row_settled(&[9.8, 10.2, 10.0], &[10.0, 10.0, 10.0], Some(1.5), true));
    // Below parity but the interval reaches the limit: unsettled.
    assert!(!row_settled(&[8.0, 11.0, 9.0], &[10.0, 10.0, 10.0], Some(1.05), true));
    // Without a limit only parity counts.
    assert!(row_settled(&[11.0, 12.0, 11.5], &[10.0, 10.0, 10.0], None, true));
    // Dropping the parity line settles a row that straddles 1.00 but is far from its limit.
    assert!(row_settled(&[9.8, 10.2, 10.0], &[10.0, 10.0, 10.0], Some(1.5), false));
    assert!(!row_settled(&[9.8, 10.2, 10.0], &[10.0, 10.0, 10.0], Some(1.5), true));
    // Fewer than three rounds, or a zero glibc time: never settled.
    assert!(!row_settled(&[5.0, 5.0], &[10.0, 10.0], None, true));
    assert!(!row_settled(&[5.0, 5.0, 5.0], &[0.0, 10.0, 10.0], None, true));
}

#[test]
fn five_round_median_stays_inside_the_three_round_interval() {
    // The property the rule relies on, checked exhaustively on a small grid: for every pair of
    // extra rounds the 5-round median ratio is inside [lmin/hmax, lmax/hmin] of the first three.
    let (l3, h3) = ([10.0, 11.0, 13.0], [9.0, 10.0, 10.5]);
    let (lo, hi) = (10.0 / 10.5, 13.0 / 9.0);
    let grid = [1.0, 5.0, 10.0, 10.5, 11.0, 12.0, 20.0, 100.0];
    for &a in &grid {
        for &b in &grid {
            for &c in &grid {
                for &d in &grid {
                    let (mut l, mut h) = (l3.to_vec(), h3.to_vec());
                    l.extend([a, b]);
                    h.extend([c, d]);
                    let m = ratio_stats(&l, &h).unwrap().0;
                    assert!(m >= lo - 1e-12 && m <= hi + 1e-12, "{a} {b} {c} {d}: {m}");
                }
            }
        }
    }
}

#[test]
fn gate_statistic_is_the_median_ratio() {
    // libniji 10, 11, 30 (median 11, one slow outlier); glibc 9, 10, 10 (median 10).
    let (median, worst) = ratio_stats(&[10.0, 30.0, 11.0], &[10.0, 9.0, 10.0]).unwrap();
    assert!((median - 1.1).abs() < 1e-12);
    // The worst ratio (diagnostic) is slowest libniji / fastest glibc.
    assert!((worst - 30.0 / 9.0).abs() < 1e-12);
    // An even number of rounds averages the middle pair.
    let (median, _) = ratio_stats(&[10.0, 20.0], &[10.0, 10.0]).unwrap();
    assert!((median - 1.5).abs() < 1e-12);
    assert!(ratio_stats(&[], &[1.0]).is_none());
    assert!(ratio_stats(&[1.0], &[0.0]).is_none());
}

#[test]
fn cycle_cpus_are_listed_one_per_line() {
    let t = "# cpu\trationale\nIntel(R) Xeon(R) CPU E3-1265L V2 @ 2.50GHz\tclock bimodal\n\nCPU X\n";
    assert_eq!(parse_cycle_cpus(t), vec!["Intel(R) Xeon(R) CPU E3-1265L V2 @ 2.50GHz".to_string(), "CPU X".to_string()]);
}

#[test]
fn fallback_rows_are_decided_on_cycles_with_ns_as_the_fallback() {
    let ns = parse_limits("C\tb\tr\t1.2\tgate\tns 1.25 x median\n").unwrap();
    let cy = parse_limits("C\tb\tr\t1.1\tgate\tcycles 1.25 x median\nC\tb\tk\t1.0\tknown_regression\tslow\n").unwrap();
    let cell = |r: Option<f64>| CycleCell { ratio: r, ghz_l: Some(1.5), ghz_g: Some(2.4) };
    let (nl, cl) = (limit_for(&ns, "C", "b", "r"), limit_for(&cy, "C", "b", "r"));
    // Canned: a clock drop on libniji's side made ns 1.38x, cycles are 1.02x: passes on cycles (time drag advisory).
    let (m, lim, v, fail, _) = decide_cycles(("b", "r"), (1.38, 1.40), nl, Some(&cell(Some(1.02))), cl);
    assert_eq!((m.as_str(), lim, v.as_str(), fail), ("cycles", Some(1.1), "ok", None));
    // Cycles over their limit fail even when ns looks fine (the other side ran slower).
    let (m, _, v, fail, _) = decide_cycles(("b", "r"), (0.85, 0.9), nl, Some(&cell(Some(1.15))), cl);
    assert_eq!((m.as_str(), v.as_str()), ("cycles", "FAIL"));
    assert!(fail.unwrap().contains("cycles ratio 1.150 exceeds the cycle limit 1.100"));
    // A missing cycles counter falls back to the ns limit and says so: 1.3 > 1.2 fails, 1.1 passes.
    let (m, lim, v, fail, _) = decide_cycles(("b", "r"), (1.3, 1.3), nl, Some(&cell(None)), cl);
    assert_eq!((m.as_str(), lim, v.as_str()), ("ns (cycles counter missing)", Some(1.2), "FAIL"));
    assert!(fail.unwrap().contains("decided on ns (cycles counter missing)"));
    let (_, _, v, _, _) = decide_cycles(("b", "r"), (1.1, 1.1), nl, None, cl);
    assert_eq!(v, "ok");
    // No cycle limit for the row: the ns limit decides; no limit at all: not gated.
    let (m, _, v, _, _) = decide_cycles(("b", "r"), (1.3, 1.3), nl, Some(&cell(Some(0.9))), None);
    assert_eq!((m.as_str(), v.as_str()), ("ns (no cycle limit)", "FAIL"));
    let (_, lim, v, fail, _) = decide_cycles(("b", "z"), (9.0, 9.0), None, Some(&cell(Some(9.0))), None);
    assert_eq!((lim, v.as_str(), fail), (None, "not gated", None));
    // A known regression on cycles is reported as known, not as an ordinary failure.
    let (_, _, v, fail, kn) = decide_cycles(("b", "k"), (1.0, 1.0), None, Some(&cell(Some(1.05))), limit_for(&cy, "C", "b", "k"));
    assert_eq!((v.as_str(), fail), ("FAIL (known regression, PERF-REGRESS)", None));
    assert!(kn.unwrap().contains("PERF-REGRESS"));
}

/// The benches of each data line of a counters table (the first column), after checking its header.
fn counters_benches(path: &Path) -> Vec<String> {
    let text = fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    assert!(text.starts_with(COUNTERS_HEADER), "{}: {text}", path.display());
    text.lines().skip(1).map(|l| l.split('\t').next().unwrap().to_string()).collect()
}

// XTASK-BENCH-OUTPUTS: no spec clause (developer tooling). Each `--counters` run (bench and bench --compare)
// rewrites counters.tsv with its own rows only and writes counters-<bench>.tsv per bench it counted, holding that
// bench's rows only; a run whose counted run fails leaves no earlier run's rows in counters.tsv.
#[test]
fn counters_files_hold_only_their_own_runs_rows() {
    use std::os::unix::fs::PermissionsExt;
    let _run = RUN_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/xtask-bench-counters-test");
    let _ = fs::remove_dir_all(&root);
    let write = |rel: &str, text: &str| {
        let p = root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, text).unwrap();
        p
    };
    let mut budgets = String::new();
    for b in ["cbench_ta", "cbench_tb", "cbench_tc"] {
        budgets.push_str(&format!("{b}\t{b}_r1\tratio_host\t1.10\ttest\n{b}\t{b}_r2\tratio_host\t1.10\ttest\n"));
        write(&format!("bench/c/{b}.c"), "/* source */\n");
    }
    write("bench/budgets.tsv", &budgets);
    write("bench/host_limits.tsv", "# none\n");
    write("bench/instr_limits.tsv", "# none\n");
    write("crates/a/src/lib.rs", "// source\n");
    write("csys/src/b.c", "/* source */\n");
    write("target/niji/libc.a", "!<arch>\n");
    write("target/niji/.profile", "release\n");
    // an earlier run of another bench
    let out = root.join("target/niji/bench");
    write("target/niji/bench/counters.tsv", &format!("{COUNTERS_HEADER}cbench_hot\told\n"));
    for b in ["cbench_ta", "cbench_tb", "cbench_tc"] {
        for (suffix, instr) in [("", 100), (".host-dynamic", 90)] {
            // cbench_tc's counted run fails
            let fail = if b == "cbench_tc" { "[ -n \"$CBENCH_COUNTERS\" ] && exit 1\n" } else { "" };
            let script = format!("#!/bin/sh\n{fail}printf '{b}_r1\\t5\\n{b}_r2\\t6\\n'\n[ -n \"$CBENCH_COUNTERS\" ] && printf 'ctr\\t{b}_r1\\t{instr}\\t50\\t0\\t0\\t{instr}\\t70\\nctr\\t{b}_r2\\t{instr}\\t50\\t0\\t0\\t{instr}\\t70\\n' >&2\nexit 0\n");
            let p = write(&format!("target/niji/bench/{b}{suffix}"), &script);
            fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).unwrap();
        }
    }
    let a = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let own = |b: &str| vec![b.to_string(), b.to_string()];

    run(&root, &a(&["--no-build", "--counters", "--runs", "1", "--only", "cbench_ta,cbench_tb"])).unwrap();
    assert_eq!(counters_benches(&out.join("counters.tsv")), [own("cbench_ta"), own("cbench_tb")].concat());
    assert_eq!(counters_benches(&out.join("counters-cbench_ta.tsv")), own("cbench_ta"));
    assert_eq!(counters_benches(&out.join("counters-cbench_tb.tsv")), own("cbench_tb"));

    run(&root, &a(&["--no-build", "--counters", "--runs", "1", "--only", "cbench_ta"])).unwrap();
    assert_eq!(counters_benches(&out.join("counters.tsv")), own("cbench_ta"));
    assert_eq!(counters_benches(&out.join("counters-cbench_ta.tsv")), own("cbench_ta"));
    assert_eq!(counters_benches(&out.join("counters-cbench_tb.tsv")), own("cbench_tb"));

    // the counted run fails: reported (not a bench failure), and nothing of the earlier runs is left in the table
    let _ = run(&root, &a(&["--no-build", "--counters", "--runs", "1", "--only", "cbench_tc"]));
    assert_eq!(counters_benches(&out.join("counters.tsv")), Vec::<String>::new());
    assert_eq!(counters_benches(&out.join("counters-cbench_tc.tsv")), Vec::<String>::new());

    compare(&root, &a(&["--compare", "--no-build", "--counters", "--runs", "1", "cbench_tb"])).unwrap();
    COMPARE_NO_BUILD.store(false, std::sync::atomic::Ordering::Relaxed);
    assert_eq!(counters_benches(&out.join("counters.tsv")), own("cbench_tb"));
    assert_eq!(counters_benches(&out.join("counters-cbench_tb.tsv")), own("cbench_tb"));
    let text = fs::read_to_string(out.join("counters-cbench_tb.tsv")).unwrap();
    // instr ratio 100/90 and both instruction counts
    assert!(text.lines().nth(1).unwrap().contains("\t1.111\t50.0\t50.0\t70.0\t70.0\t100.0\t90.0\t"), "{text}");

    // a compare run failing before its first bench is counted leaves no earlier run's rows either
    fs::remove_file(out.join("cbench_tc")).unwrap();
    let e = compare(&root, &a(&["--compare", "--no-build", "--counters", "--runs", "1", "cbench_tc"])).unwrap_err();
    COMPARE_NO_BUILD.store(false, std::sync::atomic::Ordering::Relaxed);
    assert!(e.contains("does not exist"), "{e}");
    assert_eq!(counters_benches(&out.join("counters.tsv")), Vec::<String>::new());
    let _ = fs::remove_dir_all(&root);
}
