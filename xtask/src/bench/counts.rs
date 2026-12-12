//! Counted runs: the output files, instruction counters, their spread and the cycle budget.

use super::*;

/// XTASK-BENCH-OUTPUTS: where a staged tree's runs write their outputs (relative to the staged root).
pub(crate) const STAGED_OUT: &str = "bench-out";
/// The tables a bench run writes (besides `counters-<bench>.tsv` and `<bench>.compare.tsv`): outputs, never
/// products, so `bench --stage` leaves them out of the tarball.
pub(super) const OUTPUT_FILES: [&str; 6] = ["counters.tsv", "ratio_host.tsv", "rounds.tsv", "bench_times.tsv", "decision.tsv", "measure.tsv"];

/// Whether the file `name` in `target/niji/bench` is a bench run's output (see `OUTPUT_FILES`).
pub(crate) fn is_output(name: &str) -> bool {
    OUTPUT_FILES.contains(&name) || (name.starts_with("counters-") && name.ends_with(".tsv")) || name.ends_with(".compare.tsv")
}

/// The directory a run writes its tables to: `target/niji/bench`, or `bench-out/` at the root of a staged tree
/// (one holding `bench-stage.manifest`), so a run never writes into the staged products and the same unpacked
/// tree can be run any number of times (XTASK-BENCH-OUTPUTS).
pub(crate) fn out_dir(root: &Path) -> Result<std::path::PathBuf, String> {
    let dir = if root.join(crate::benchstage::MANIFEST).is_file() { root.join(STAGED_OUT) } else { root.join("target/niji/bench") };
    fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    Ok(dir)
}

/// The columns of `counters.tsv` and `counters-<bench>.tsv` (both `bench --counters` and `bench --compare --counters`).
pub(super) const COUNTERS_HEADER: &str = "bench\trow\tns_ratio\tcycles_ratio\tuops_ratio\tinstr_ratio\tniji_cycles\tglibc_cycles\tniji_uops\tglibc_uops\tniji_instr\tglibc_instr\tspread\tsuspect\n";

/// One `counters.tsv` line: libniji (`l`) and glibc dynamic (`g`) counters per operation (`parse_counters` order),
/// the ns ratio when known, the spread over the counted runs and the sanity flags.
pub(super) fn counters_line(b: &str, row: &str, ns: Option<f64>, l: &[f64; 6], g: &[f64; 6], spread: &str, flags: &str) -> String {
    let q = |a: f64, b: f64| if a > 0.0 && b > 0.0 { Some(a / b) } else { None };
    let cell = |x: Option<f64>| x.map_or("-".to_string(), |v| format!("{v:.3}"));
    let abs = |v: f64| if v > 0.0 { format!("{v:.1}") } else { "-".to_string() };
    let (cy, up, ins) = (q(l[1], g[1]), q(l[5], g[5]), q(l[0], g[0]));
    format!("{b}\t{row}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{spread}\t{flags}\n", cell(ns), cell(cy), cell(up), cell(ins), abs(l[1]), abs(g[1]), abs(l[5]), abs(g[5]), abs(l[0]), abs(g[0]))
}

/// XTASK-BENCH-OUTPUTS: writes the counted rows of THIS run (`lines`: bench, line). `counters.tsv` is rewritten
/// with every row of this run and nothing else (no row of an earlier run of another bench survives in it, also
/// when this run's counting failed part-way), and `counters-<bench>.tsv` with the rows of that bench, for each
/// bench of `benches` (the ones this run counted; one without a counted row gets the header only).
pub(super) fn write_counters(dir: &Path, benches: &[&str], lines: &[(String, String)]) -> Result<(), String> {
    let put = |name: String, b: Option<&str>| {
        let body: String = lines.iter().filter(|(lb, _)| b.is_none_or(|b| lb == b)).map(|(_, l)| l.as_str()).collect();
        let path = dir.join(name);
        fs::write(&path, format!("{COUNTERS_HEADER}{body}")).map_err(|e| format!("{}: {e}", path.display()))
    };
    put("counters.tsv".into(), None)?;
    for b in benches {
        put(format!("counters-{b}.tsv"), Some(b))?;
    }
    println!("bench: counters of this run in {} (all rows) and counters-<bench>.tsv for {}", dir.join("counters.tsv").display(), if benches.is_empty() { "no bench".to_string() } else { benches.join(", ") });
    Ok(())
}

/// Writes the cumulative `measure.tsv` of a compare run (header plus the rows of every bench finished so far).
pub(super) fn flush_measure(root: &Path, measure: &str) -> Result<std::path::PathBuf, String> {
    let dir = out_dir(root)?;
    let path = dir.join("measure.tsv");
    fs::write(&path, measure).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(path)
}

/// The C benches with a `ratio_host` row anywhere in bench/budgets.tsv: those have a host build to count
/// against. Computed on the WHOLE table, before `--only`/`--rows`/`--affected` filter it.
pub(super) fn host_capable_benches<'a>(rows: &[Vec<&'a str>]) -> std::collections::BTreeSet<&'a str> {
    rows.iter().filter(|r| r.get(2) == Some(&"ratio_host")).filter_map(|r| r.first().copied()).filter(|b| b.starts_with("cbench_")).collect()
}

/// The benches of a counted run: every selected C bench (in run order, once) that has a host build. A bench
/// selected only through a `max_ns` or `ratio_to` row still counts (its rows are counted on both sides).
pub(super) fn counted_benches<'a>(benches: &[&'a str], host_capable: &std::collections::BTreeSet<&str>) -> Vec<&'a str> {
    let mut seen = std::collections::BTreeSet::new();
    benches.iter().copied().filter(|b| host_capable.contains(b) && seen.insert(*b)).collect()
}

/// The row filter in force, for messages: `--only`, `--rows`/`--rows-file`, `--affected`, or the full bench.
pub(super) fn filter_desc(only: Option<&[String]>, rows: Option<&std::collections::BTreeSet<(String, String)>>, affected: Option<&str>) -> String {
    let mut parts = Vec::new();
    if let Some(o) = only {
        parts.push(format!("--only {}", o.join(",")));
    }
    if let Some(base) = affected {
        parts.push(format!("--affected {base}"));
    } else if let Some(r) = rows {
        parts.push(format!("--rows {}", r.iter().map(|(b, r)| format!("{b}/{r}")).collect::<Vec<_>>().join(",")));
    }
    if parts.is_empty() { "the full bench".into() } else { parts.join(" ") }
}

/// A counters table with no row is an error naming the filter, never a silent empty table (MKSTEMP-LONG-2 lost a
/// run to one): only C benches with a host build (a `ratio_host` row in bench/budgets.tsv) are counted.
pub(super) fn check_counted(rows: usize, filter: &str) -> Result<(), String> {
    if rows > 0 {
        return Ok(());
    }
    Err(format!("bench --counters: the counters table is empty for {filter}: no selected row of a C bench with a host build (a `ratio_host` row in bench/budgets.tsv) was counted (on both sides, or on libniji with --niji-only)"))
}

/// The `ctr<TAB>row<TAB>instructions<TAB>cycles<TAB>branch-misses<TAB>L1d-misses<TAB>user-instructions`
/// lines (a trailing `uops` field, `-1` when the PMU lacks it) of a counted run (`bench/c/cbench_counters.h`), per row; other lines are ignored.
pub(crate) fn parse_counters(stderr: &[u8]) -> BTreeMap<String, [f64; 6]> {
    let mut m = BTreeMap::new();
    for line in String::from_utf8_lossy(stderr).lines() {
        let f: Vec<&str> = line.split('\t').collect();
        if (f.len() == 7 || f.len() == 8) && f[0] == "ctr" {
            let mut v = [-1.0f64; 6];
            for (i, x) in f[2..].iter().enumerate() {
                v[i] = x.trim().parse().unwrap_or(-1.0);
            }
            m.insert(f[1].to_string(), v);
        }
    }
    m
}

/// The three `--counters` summary cells for one row: instructions per operation for libniji and for glibc
/// (dynamic), and their ratio (libniji / glibc); `-` where a side has no counted value (TOOLS-2).
pub(super) fn instr_cells(niji: Option<&[f64; 6]>, glibc: Option<&[f64; 6]>) -> String {
    let get = |v: Option<&[f64; 6]>| v.map(|v| v[0]).filter(|&x| x > 0.0);
    let (l, g) = (get(niji), get(glibc));
    let f = |x: Option<f64>| x.map_or("-".to_string(), |x| format!("{x:.1}"));
    let ratio = match (l, g) {
        (Some(l), Some(g)) => format!("{:.2}", l / g),
        _ => "-".into(),
    };
    format!("{} | {} | {ratio}", f(l), f(g))
}

/// Median counters of one row, the spread over the counted runs, the median ns/op of those runs, and the lowest and
/// highest instructions per call over the runs (`COUNT-SPREAD`).
pub(super) type CountedRow = ([f64; 6], f64, f64, (f64, f64));

/// How many counted runs each side gets (`--count-runs N`; default 3, TOOLS-6). More runs make `COUNT-SPREAD` a
/// repeat test of the instruction counts (BUILD-REPRODUCIBLE-PATHS).
pub(super) static COUNT_RUNS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(3);

/// BUILD-REPRODUCIBLE-PATHS (#7550): a row with an instruction limit whose libniji count moved, over the counted runs,
/// by more than the limits' tolerance (max(2 instructions, 2%) of its lowest count, `bench/instr_limits.tsv`). Its
/// limit check would pass or fail by chance, so the run fails and names it (the counted runs execute with address
/// randomisation off, `bench/c/cbench_counters.h`; what is left is the kernel's share: interrupts taken while the row
/// runs count in its user+kernel instructions).
pub(super) fn check_count_spread(limits: &[InstrLimit], cpu: &str, range: &BTreeMap<(String, String), (f64, f64)>, selected: &std::collections::BTreeSet<(String, String)>) -> Vec<String> {
    let mut out = Vec::new();
    for l in limits.iter().filter(|l| l.applies(cpu) && selected.contains(&(l.bench.clone(), l.row.clone()))) {
        let Some(&(lo, hi)) = range.get(&(l.bench.clone(), l.row.clone())) else { continue };
        let tol = (0.02 * lo).max(2.0);
        if hi - lo > tol {
            out.push(format!("{}/{}: instructions per call moved {lo:.1} to {hi:.1} over the counted runs, more than the tolerance {tol:.1} of its limit (COUNT-SPREAD): the count is not deterministic", l.bench, l.row));
        }
    }
    out
}

/// One counted run (`CBENCH_COUNTERS=1`) of the libniji build and of the host C library per benchmark, outside
/// the timed rounds, and a compact table per row: libniji/glibc ratios of ns (the timing rounds' median, when
/// given), cycles, uops (issued) and instructions; `-` where the PMU lacks the event (TOOLS-5, MEASUREMENT RULE:
/// time decides, counts explain). Also `counters.tsv` and `counters-<bench>.tsv` in `out_dir` (per-op values of
/// both sides; `write_counters`), written also when a counted run fails, with the rows counted before it.
/// `niji_only` (`--niji-only`, CI-INSTR-COUNTED-PATH): no host build and no host-side counted run; every libniji row
/// is in the table with `-` for the glibc columns and every ratio.
pub(super) fn counted_table(root: &Path, names: &[&str], no_build: bool, ns_ratio: &BTreeMap<(String, String), f64>, niji_only: bool) -> Result<Counted, String> {
    let (mut lines, mut started) = (Vec::new(), Vec::new());
    let res = count_rows(root, names, (no_build, niji_only), ns_ratio, &mut lines, &mut started);
    write_counters(&out_dir(root)?, &started, &lines)?;
    res
}

/// The counted runs of `counted_table`; each table line goes to `lines` (bench, line), each bench it starts to `started`.
pub(super) fn count_rows<'a>(root: &Path, names: &[&'a str], (no_build, niji_only): (bool, bool), ns_ratio: &BTreeMap<(String, String), f64>, lines: &mut Vec<(String, String)>, started: &mut Vec<&'a str>) -> Result<Counted, String> {
    let mut instr: BTreeMap<(String, String), f64> = BTreeMap::new();
    let mut instr_range: BTreeMap<(String, String), (f64, f64)> = BTreeMap::new();
    let mut cyc: BTreeMap<(String, String), CycleCell> = BTreeMap::new();
    let mut printed = 0usize;
    NO_BUILD.store(no_build, std::sync::atomic::Ordering::Relaxed);
    if niji_only {
        println!("\ncounters per operation (median of {} counted runs of libniji only, --niji-only: glibc columns and ratios `-`; `-` = event not available):", COUNT_RUNS.load(std::sync::atomic::Ordering::Relaxed));
    } else {
        println!("\ncounters per operation (median of {} counted runs per side; ratio = libniji / glibc dynamic; `-` = event not available):", COUNT_RUNS.load(std::sync::atomic::Ordering::Relaxed));
    }
    println!("{:<14} {:<26} {:>7} {:>7} {:>7} {:>7}  {:>9} {:>9} {:>9}", "bench", "row", "ns", "cycles", "uops", "instr", "cyc/op L", "cyc/op G", "spread L/G");
    let q = |a: f64, b: f64| if a > 0.0 && b > 0.0 { Some(a / b) } else { None };
    let cell = |x: Option<f64>| x.map_or("-".to_string(), |v| format!("{v:.3}"));
    let abs = |v: f64| if v > 0.0 { format!("{v:.1}") } else { "-".to_string() };
    // The glibc side of a `--niji-only` row: no counter, no spread, no time (every ratio and G cell prints `-`).
    let uncounted: CountedRow = ([-1.0; 6], 0.0, 0.0, (0.0, 0.0));
    for b in names {
        started.push(b);
        let host = if niji_only { None } else { Some(host_build_cached(root, b)?) };
        let niji = if no_build { root.join(format!("target/niji/bench/{b}")) } else { c_build(root, b, Build::Niji)? };
        // TOOLS-6: three counted runs per side; per row the MEDIAN of every column, a spread column, and sanity flags.
        let run3 = |exe: &Path| -> Result<BTreeMap<String, CountedRow>, String> {
            let mut runs = Vec::new();
            for _ in 0..COUNT_RUNS.load(std::sync::atomic::Ordering::Relaxed) {
                let out = bench_output(c_command(b, exe).env("CBENCH_COUNTERS", "1")).map_err(|e| format!("{b}: {e}"))?;
                if !out.status.success() {
                    return Err(format!("{b} (counted run) failed"));
                }
                runs.push((parse_counters(&out.stderr), parse_rows(b, &out.stdout).unwrap_or_default().into_iter().collect::<BTreeMap<_, _>>()));
            }
            let mut res = BTreeMap::new();
            for row in runs[0].0.keys() {
                let all: Vec<&[f64; 6]> = runs.iter().filter_map(|r| r.0.get(row)).collect();
                if all.len() < 2 {
                    continue;
                }
                let mut med = [-1.0f64; 6];
                for (k, m) in med.iter_mut().enumerate() {
                    let v: Vec<f64> = all.iter().map(|x| x[k]).filter(|&x| x >= 0.0).collect();
                    if v.len() == all.len() {
                        *m = stats(&v).0;
                    }
                }
                let spread = |k: usize| {
                    let v: Vec<f64> = all.iter().map(|x| x[k]).collect();
                    let (m, lo, hi) = stats(&v);
                    if m > 0.0 { (hi - lo) / m } else { 0.0 }
                };
                let ns: Vec<f64> = runs.iter().filter_map(|r| r.1.get(row).copied()).collect();
                let (_, ilo, ihi) = stats(&all.iter().map(|x| x[0]).collect::<Vec<f64>>());
                res.insert(row.clone(), (med, spread(1).max(spread(0)), if ns.is_empty() { 0.0 } else { stats(&ns).0 }, (ilo, ihi)));
            }
            Ok(res)
        };
        let l = run3(&niji)?;
        let g = match &host {
            Some(h) => run3(h)?,
            None => BTreeMap::new(),
        };
        for (row, (lv, lsp, lns, irange)) in &l {
            if lv[0] > 0.0 {
                instr.insert((b.to_string(), row.clone()), lv[0]);
                instr_range.insert((b.to_string(), row.clone()), *irange);
            }
            let Some((gv, gsp, gns, _)) = g.get(row).or(niji_only.then_some(&uncounted)) else { continue };
            let ns = ns_ratio.get(&(b.to_string(), row.clone())).copied();
            let (cy, up, ins) = (q(lv[1], gv[1]), q(lv[5], gv[5]), q(lv[0], gv[0]));
            // FALLBACK-CYCLES: the clock each side ran at in its counted runs (cycles per ns = GHz).
            cyc.insert((b.to_string(), row.clone()), CycleCell { ratio: cy, ghz_l: q(lv[1], *lns), ghz_g: q(gv[1], *gns) });
            // Sanity (TOOLS-6): instr/op < 1, IPC > 6, or implied clock (cycles/ns of the counted run) outside 0.5-5 GHz
            // = the value is not believed. Judge by ns; short rows: trust the instruction column. DVFS moves the clock
            // between runs, so no tighter check than this is sound.
            let mut flags = String::new();
            for (tag, v, n) in [("L", lv, *lns), ("G", gv, *gns)] {
                if v[0] >= 0.0 && v[0] < 1.0 {
                    flags.push_str(&format!(" {tag}:instr<1"));
                }
                if v[0] > 0.0 && v[1] > 0.0 && v[0] / v[1] > 6.0 {
                    flags.push_str(&format!(" {tag}:IPC>6"));
                }
                if v[1] > 0.0 && n > 0.0 && !(0.5..=5.0).contains(&(v[1] / n)) {
                    flags.push_str(&format!(" {tag}:GHz={:.2}", v[1] / n));
                }
            }
            let sp = if niji_only { format!("{:.0}%/-", lsp * 100.0) } else { format!("{:.0}%/{:.0}%", lsp * 100.0, gsp * 100.0) };
            printed += 1;
            println!("{b:<14} {row:<26} {:>7} {:>7} {:>7} {:>7}  {:>9} {:>9} {:>9}{}", cell(ns), cell(cy), cell(up), cell(ins), abs(lv[1]), abs(gv[1]), sp, if flags.is_empty() { String::new() } else { format!("  SUSPECT:{flags}") });
            lines.push((b.to_string(), counters_line(b, row, ns, lv, gv, &sp, flags.trim())));
        }
    }
    Ok(Counted { instr, instr_range, cyc, rows: printed })
}

/// What the counted runs measured: instructions per call of libniji (the instruction limits) and, per row, the
/// cycles ratio and the clock of each side (FALLBACK-CYCLES).
pub(super) struct Counted {
    /// How many rows the table printed (both sides counted; with `--niji-only`, libniji counted).
    pub(super) rows: usize,
    pub(super) instr: BTreeMap<(String, String), f64>,
    /// The lowest and highest libniji instructions per call over the counted runs (`check_count_spread`).
    pub(super) instr_range: BTreeMap<(String, String), (f64, f64)>,
    pub(super) cyc: BTreeMap<(String, String), CycleCell>,
}

/// One row's cycles: libniji/glibc ratio of the median cycles per call (user+kernel, `PERF_COUNT_HW_CPU_CYCLES`
/// without `exclude_kernel`), and each side's GHz (cycles / ns of its counted runs). `None` = no counter.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct CycleCell {
    pub(super) ratio: Option<f64>,
    pub(super) ghz_l: Option<f64>,
    pub(super) ghz_g: Option<f64>,
}

/// FALLBACK-CYCLES (owner ruling 2026-10-10): CPU models whose clock varies run to run (low-power Ivy Bridge:
/// 1.5-2.5 GHz for both libraries alike) decide their ratio_host rows on CYCLES, not ns. One line per CPU model
/// in this file (`cpu<TAB>rationale`); the cycle limits are in `CYCLE_LIMITS` (the host_limits.tsv format).
pub(super) const CYCLE_CPUS: &str = "bench/cycle_cpus.tsv";
pub(super) const CYCLE_LIMITS: &str = "bench/host_cycle_limits.tsv";

pub(super) fn parse_cycle_cpus(text: &str) -> Vec<String> {
    text.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()).filter_map(|l| l.split('\t').next()).map(|c| c.trim().to_string()).collect()
}

/// The decision of one ratio_host row on a cycles CPU: on the cycles ratio when there is one and a cycle limit
/// for the row; otherwise on the ns median and the ns limit (so a missing counter or a row without a cycle limit
/// is still gated as before, and says so). Returns (metric, limit shown, verdict, failure, known regression).
pub(super) fn decide_cycles(key: (&str, &str), ns: (f64, f64), ns_lim: Option<&Limit>, cell: Option<&CycleCell>, cyc_lim: Option<&Limit>) -> (String, Option<f64>, String, Option<String>, Option<String>) {
    let (bench, name) = key;
    let (med, worst) = ns;
    let (metric, value, lim) = match (cell.and_then(|c| c.ratio), cyc_lim) {
        (Some(c), Some(l)) => ("cycles", c, Some(l)),
        (None, Some(_)) => ("ns (cycles counter missing)", med, ns_lim),
        (_, None) => ("ns (no cycle limit)", med, ns_lim),
    };
    let Some(l) = lim else {
        return (metric.to_string(), None, "not gated".to_string(), None, None);
    };
    if value <= l.limit {
        return (metric.to_string(), Some(l.limit), "ok".to_string(), None, None);
    }
    let what = if metric == "cycles" { format!("cycles ratio {value:.3} exceeds the cycle limit {:.3} (ns median {med:.3}, advisory)", l.limit) } else { format!("median ratio {value:.3} exceeds the limit {:.3} (worst {worst:.2}; decided on {metric})", l.limit) };
    match l.status {
        Status::Gate => (metric.to_string(), Some(l.limit), "FAIL".to_string(), Some(format!("{bench}/{name}: {what} ({})", l.why)), None),
        Status::KnownRegression => (metric.to_string(), Some(l.limit), "FAIL (known regression, PERF-REGRESS)".to_string(), None, Some(format!("{bench}/{name}: {what}: known regression, PERF-REGRESS ({})", l.why))),
    }
}

/// Runs a C benchmark command and collects its output. The private-/dev/shm route (`private_shm`: root through
/// `sudo -n`) runs contained (`contain::output`, `docs/testing/harness-containment.md`): as the first process of a
/// PID namespace of its own that ends with it or with this process, so a killed xtask leaves no root process.
/// It is wrapped here, not in `private_shm`, because the callers add variables (`CBENCH_COUNTERS`, `CBENCH_ROWS`)
/// after the command is built: [`past_sudo`] carries them past `sudo` to the route's script. `NIJI_CONTAINED=none`
/// in xtask's environment runs the route uncontained (the caller's opt-out, as for `tools/contained.sh`; used by the
/// count check that compares both forms).
pub(crate) fn bench_output(c: &mut Command) -> std::io::Result<std::process::Output> {
    if !is_root_route(c) {
        return c.output();
    }
    let mut c = past_sudo(c);
    if std::env::var_os("NIJI_CONTAINED").is_some_and(|v| v == "none") { c.output() } else { crate::contain::output(&c) }
}
