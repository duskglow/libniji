//! What a run is judged against: the run route, instruction and timing limits, settling, and the verdicts.

use super::*;

/// The root route with the `CBENCH_*` variables set on it carried past `sudo`, which resets the environment:
/// `sudo -n env CBENCH_COUNTERS=1 ... unshare ...` (the route's script hands them on to the bench). Without this
/// the bench never saw them: a `--rows` filter ran every row and a counted run printed no counters. Program, arguments, other variables and
/// working directory are kept.
pub(super) fn past_sudo(c: &Command) -> Command {
    let mut args = c.get_args();
    let mut n = Command::new(c.get_program());
    n.args(args.next());
    let carried: Vec<std::ffi::OsString> = c
        .get_envs()
        .filter_map(|(k, v)| {
            let v = v.filter(|_| k.to_string_lossy().starts_with("CBENCH_"))?;
            let mut kv = k.to_os_string();
            kv.push("=");
            kv.push(v);
            Some(kv)
        })
        .collect();
    if !carried.is_empty() {
        n.arg("env").args(carried);
    }
    n.args(args);
    n.env_clear();
    for (k, v) in c.get_envs() {
        if let Some(v) = v {
            n.env(k, v);
        }
    }
    if let Some(d) = c.get_current_dir() {
        n.current_dir(d);
    }
    n
}

/// Whether `c` is the private-/dev/shm route, which starts root processes.
pub(super) fn is_root_route(c: &Command) -> bool {
    c.get_program() == "sudo"
}

pub(super) fn private_shm(exe: &Path, tunables: Option<&str>) -> Command {
    let id = |flag: &str| Command::new("id").arg(flag).output().ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string());
    let sudo = Command::new("sudo").args(["-n", "true"]).status().is_ok_and(|s| s.success());
    let setpriv = Command::new("setpriv").arg("--version").output().is_ok_and(|o| o.status.success());
    match (sudo && setpriv, id("-u"), id("-g")) {
        (true, Some(u), Some(g)) => {
            // contain: inside(`bench_output` runs this route through contain::output, once its environment is set)
            let mut c = Command::new("sudo");
            c.args(["-n", "unshare", "-m", "sh", "-c", "u=$1; g=$2; P=$3; H=$4; T=$5; shift 5; mount -t tmpfs -o mode=1777 tmpfs /dev/shm && setpriv --reuid=\"$u\" --regid=\"$g\" --init-groups env -i PATH=\"$P\" HOME=\"$H\" ${T:+GLIBC_TUNABLES=\"$T\"} ${CBENCH_ROWS:+CBENCH_ROWS=\"$CBENCH_ROWS\"} ${CBENCH_COUNTERS:+CBENCH_COUNTERS=\"$CBENCH_COUNTERS\"} \"$@\"", "sh"]).arg(u).arg(g).arg(BENCH_ENV[0].1).arg(BENCH_ENV[1].1).arg(tunables.unwrap_or("")).arg(exe);
            c
        }
        _ => Command::new(exe),
    }
}

/// The CPU model string (`model name` in `/proc/cpuinfo`), which keys the `ratio_host` limits in
/// `bench/host_limits.tsv`; `?` when it cannot be read.
pub(super) fn cpu_model() -> String {
    fs::read_to_string("/proc/cpuinfo")
        .ok()
        .and_then(|t| cpu_model_of(&t))
        .unwrap_or_else(|| "?".into())
}

/// The first `model name` line of a `/proc/cpuinfo` text.
pub(super) fn cpu_model_of(cpuinfo: &str) -> Option<String> {
    cpuinfo.lines().find(|l| l.starts_with("model name")).and_then(|l| l.split_once(':')).map(|(_, v)| v.trim().to_string()).filter(|v| !v.is_empty())
}

/// ICOUNT-LIMITS: the file of instruction-per-call limits (see `check_instr_limits`).
pub(super) const INSTR_LIMITS: &str = "bench/instr_limits.tsv";

/// One line of `bench/instr_limits.tsv`: the most instructions per call libniji may execute in one row (the
/// median of the counted runs, `bench/c/cbench_counters.h`).
#[derive(Debug, PartialEq)]
pub(super) struct InstrLimit {
    pub(super) cpu: String,
    pub(super) bench: String,
    pub(super) row: String,
    pub(super) max: f64,
}

impl InstrLimit {
    /// `*` applies to every CPU; otherwise the `model name` must match exactly.
    pub(super) fn applies(&self, cpu: &str) -> bool {
        self.cpu == "*" || self.cpu == cpu
    }
}

/// Parses `bench/instr_limits.tsv` (columns `cpu bench row max_instr rationale`; `#` and blank lines ignored).
pub(super) fn parse_instr_limits(text: &str) -> Result<Vec<InstrLimit>, String> {
    let mut v = Vec::new();
    for line in text.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()) {
        let f: Vec<&str> = line.split('\t').collect();
        if f.len() < 4 {
            return Err(format!("{INSTR_LIMITS}: expected at least 4 columns: `{line}`"));
        }
        let max = f[3].trim().parse::<f64>().ok().filter(|m| *m > 0.0).ok_or(format!("{INSTR_LIMITS}: {}/{}: bad limit `{}`", f[1], f[2], f[3]))?;
        v.push(InstrLimit { cpu: f[0].to_string(), bench: f[1].to_string(), row: f[2].to_string(), max });
    }
    Ok(v)
}

/// The failures of the instruction limits for this CPU: a limited row (among the `selected` rows of a bench that
/// was counted) whose libniji instructions per call exceed the limit, or that has no counted value at all. Instruction
/// counts are near-deterministic, unlike the time of a one-offset row (code placement moves it +-10%).
pub(super) fn check_instr_limits(limits: &[InstrLimit], cpu: &str, instr: &BTreeMap<(String, String), f64>, selected: &std::collections::BTreeSet<(String, String)>, counted: &[&str]) -> Vec<String> {
    let mut out = Vec::new();
    for l in limits.iter().filter(|l| l.applies(cpu) && counted.contains(&l.bench.as_str()) && selected.contains(&(l.bench.clone(), l.row.clone()))) {
        match instr.get(&(l.bench.clone(), l.row.clone())) {
            Some(&v) if v > l.max => out.push(format!("{}/{}: {v:.1} instructions per call exceed the limit {} ({INSTR_LIMITS}; INSTR-REGRESS)", l.bench, l.row, l.max)),
            Some(_) => {}
            None => out.push(format!("{}/{}: no counted instruction value, the limit {} could not be checked ({INSTR_LIMITS})", l.bench, l.row, l.max)),
        }
    }
    out
}

/// How a `ratio_host` limit is enforced: `gate` is an ordinary regression limit; `known_regression`
/// is a limit the row is known to exceed (a confirmed slowdown, kept at its earlier bound): the
/// failure is printed, labelled, and still fails the run, so it cannot be overlooked.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Status {
    Gate,
    KnownRegression,
}

/// One line of `bench/host_limits.tsv`: the limit on the median libniji/glibc ratio of one row on
/// one CPU model.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Limit {
    pub(super) cpu: String,
    pub(super) bench: String,
    pub(super) row: String,
    pub(super) limit: f64,
    pub(super) status: Status,
    pub(super) why: String,
}

/// Parses `bench/host_limits.tsv` (columns `cpu bench row limit status rationale`; `#` lines and
/// blank lines are skipped).
pub(super) fn parse_limits(text: &str) -> Result<Vec<Limit>, String> {
    let mut v = Vec::new();
    for line in text.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()) {
        let f: Vec<&str> = line.split('\t').collect();
        let [cpu, bench, row, limit, status, why] = f.as_slice() else {
            return Err(format!("host_limits.tsv: expected 6 columns: `{line}`"));
        };
        let limit = limit.parse::<f64>().map_err(|e| format!("host_limits.tsv: {bench}/{row}: bad limit `{limit}`: {e}"))?;
        let status = match *status {
            "gate" => Status::Gate,
            "known_regression" => Status::KnownRegression,
            s => return Err(format!("host_limits.tsv: {bench}/{row}: unknown status `{s}`")),
        };
        v.push(Limit { cpu: cpu.to_string(), bench: bench.to_string(), row: row.to_string(), limit, status, why: why.to_string() });
    }
    Ok(v)
}

/// The limit of `bench`/`row` for the CPU model `cpu` (exact string match), if there is one.
pub(super) fn limit_for<'a>(limits: &'a [Limit], cpu: &str, bench: &str, row: &str) -> Option<&'a Limit> {
    limits.iter().find(|l| l.cpu == cpu && l.bench == bench && l.row == row)
}

/// The gate statistic of one row: the same-run median libniji/glibc ratio (the ratio of the two
/// builds' medians over the rounds, as `--compare` prints it), and the worst ratio (slowest
/// libniji round / fastest glibc round), which is a diagnostic only. `None` without data or with
/// a zero glibc time.
pub(super) fn ratio_stats(niji: &[f64], host: &[f64]) -> Option<(f64, f64)> {
    if niji.is_empty() || host.is_empty() {
        return None;
    }
    let (lm, _, lmax) = stats(niji);
    let (hm, hmin, _) = stats(host);
    if hm <= 0.0 || hmin <= 0.0 {
        return None;
    }
    Some((lm / hm, lmax / hmin))
}

/// Rounds every `ratio_host` benchmark runs before the adaptive rule looks at it (BENCH-TP).
pub(super) const ROUNDS_FIRST: usize = 3;

/// The adaptive-rounds rule (BENCH-TP): can rounds 4 and 5 change what this row reports? The gate
/// statistic is median(libniji) / median(glibc). The median of 5 values, 3 of which are known, lies
/// between the minimum and maximum of those 3, so with 3 rounds in hand the final statistic lies in
/// [lmin / hmax, lmax / hmin] whatever the last two rounds bring. The row is settled when that
/// whole interval is on one side of every line its verdict depends on: the regression limit (if
/// the CPU has one) and the parity line 1.00. Settled rows cannot change their gate verdict or
/// their side of parity; only the printed median and the informational 1.10 target flag may differ
/// in the last digits. `parity` false (`BENCH_SETTLE_PARITY=0`) drops the parity line: only the
/// limit has to be settled, and rows near 1.00 are left to the back-to-back rerun they get anyway.
pub(super) fn row_settled(niji: &[f64], host: &[f64], limit: Option<f64>, parity: bool) -> bool {
    if niji.len() < ROUNDS_FIRST || host.len() < ROUNDS_FIRST {
        return false;
    }
    let (_, lmin, lmax) = stats(niji);
    let (_, hmin, hmax) = stats(host);
    if hmin <= 0.0 || hmax <= 0.0 {
        return false;
    }
    let (lo, hi) = (lmin / hmax, lmax / hmin);
    [parity.then_some(1.0), limit].into_iter().flatten().all(|line| hi <= line || lo > line)
}

pub(super) type Rounds = BTreeMap<(String, String), Vec<f64>>;

/// Every `ratio_host` row of benchmark `b` is settled (see `row_settled`).
pub(super) fn bench_settled(b: &str, rows: &[Vec<&str>], limits: &[Limit], cpu: &str, parity: bool, lr: &Rounds, hr: &Rounds) -> bool {
    rows.iter().filter(|r| r.first() == Some(&b) && r.get(2) == Some(&"ratio_host")).all(|r| {
        let key = (b.to_string(), r[1].to_string());
        let limit = limit_for(limits, cpu, b, r[1]).map(|l| l.limit);
        row_settled(lr.get(&key).map(Vec::as_slice).unwrap_or(&[]), hr.get(&key).map(Vec::as_slice).unwrap_or(&[]), limit, parity)
    })
}

/// The target for `ratio_host` rows (owner, 2026-10-05): within about 10% of glibc. A miss is
/// informational; the regression limit is the gate.
pub(super) const TARGET: f64 = 1.10;

/// CI-INSTR-COUNTED-PATH: the selected benches that get timing rounds, in run order. A plain run times every one;
/// `--counters-only` times none, or only those `--time-only` names (each must be a selected bench: a misspelt name
/// would otherwise time nothing and drop its `max_ns` rows from the run without a word).
pub(super) fn timed_benches<'a>(benches: &[&'a str], counters_only: bool, time_only: Option<&[String]>) -> Result<Vec<&'a str>, String> {
    if !counters_only {
        return Ok(benches.to_vec());
    }
    let Some(names) = time_only else { return Ok(Vec::new()) };
    if let Some(bad) = names.iter().find(|n| !benches.contains(&n.as_str())) {
        return Err(format!("--time-only: `{bad}` is not a selected bench (selected: {})", benches.join(", ")));
    }
    Ok(benches.iter().copied().filter(|b| names.iter().any(|n| n == b)).collect())
}

/// The `ratio_host` limits in force on this machine (`bench/host_limits.tsv` and its CPU model; `cycle_cpu`: the CPU
/// is in `bench/cycle_cpus.tsv`, so these rows are decided on cycles after the counted run).
pub(super) struct HostLimits<'a> {
    pub(super) limits: &'a [Limit],
    pub(super) cpu: &'a str,
    pub(super) cycle_cpu: bool,
}

/// The verdicts of the timed budget rows (`judge_rows`).
#[derive(Debug, Default)]
pub(super) struct Judged {
    pub(super) failures: Vec<String>,
    pub(super) known: Vec<String>,
    /// Cycles CPU: ratio_host rows decided after the counted run (bench, row, ns median, ns worst).
    pub(super) pending: Vec<(String, String, f64, f64)>,
    /// `ratio_host.tsv`.
    pub(super) out_tsv: String,
    pub(super) ratio_rows: usize,
    pub(super) target_misses: usize,
    pub(super) ungated: usize,
    /// Rows of a timed bench (all judged) and rows of a bench that got no timing round (not judged here).
    pub(super) timed_rows: usize,
    pub(super) untimed_rows: usize,
}

/// Judges every budget row of a timed bench against the medians over the rounds (`max_ns`, `ratio_to`) and the
/// `ratio_host` limits for this CPU; a timed row without a value is an error (`not measured`). The rows of a bench
/// outside `timed` (`--counters-only`, `--time-only`) are skipped and only counted: their instruction limits are
/// checked on the counted run, their time budgets by a timed run (the merge bench).
pub(super) fn judge_rows(rows: &[Vec<&str>], timed: &[&str], niji_rounds: &Rounds, host_rounds: &Rounds, host: &HostLimits) -> Result<Judged, String> {
    let HostLimits { limits, cpu, cycle_cpu } = *host;
    // The value a max_ns / ratio_to row uses is the median over the rounds.
    let mut results: BTreeMap<(String, String), f64> = BTreeMap::new();
    for ((b, name), v) in niji_rounds {
        let (median, ..) = stats(v);
        println!("{b:<14} {name:<26} {median:>10.2} ns/op");
        results.insert((b.clone(), name.clone()), median);
    }
    let mut j = Judged { out_tsv: String::from("cpu\tbench\trow\thost_median\tniji_median\tmedian_ratio\tworst_ratio\tlimit\tstatus\n"), ..Judged::default() };
    if !timed.is_empty() {
        println!("\nratio_host rows (median libniji/glibc ratio over the rounds run; worst = slowest libniji / fastest glibc, diagnostic only; target {TARGET}):");
    }
    for r in rows {
        let [bench, name, rule, bound, ..] = r.as_slice() else {
            return Err(format!("budgets.tsv: short row {r:?}"));
        };
        if !timed.contains(bench) {
            j.untimed_rows += 1;
            continue;
        }
        j.timed_rows += 1;
        let key = (bench.to_string(), name.to_string());
        let got = *results.get(&key).ok_or(format!("{bench}/{name}: not measured"))?;
        let (limit, what) = match *rule {
            "max_ns" => (bound.parse::<f64>().map_err(|e| e.to_string())?, format!("{bound} ns")),
            "ratio_to" => {
                let (factor, other) = bound.split_once('x').ok_or(format!("{bench}/{name}: bad ratio `{bound}`"))?;
                let base = *results.get(&(bench.to_string(), other.to_string())).ok_or(format!("{bench}/{other}: not measured"))?;
                (factor.parse::<f64>().map_err(|e| e.to_string())? * base, format!("{factor} x {other} = {:.2} ns", factor.parse::<f64>().unwrap_or(0.0) * base))
            }
            "ratio_host" => {
                j.ratio_rows += 1;
                let target = bound.parse::<f64>().map_err(|e| format!("{bench}/{name}: {e}"))?;
                let (lv, hv) = (niji_rounds.get(&key).map(Vec::as_slice).unwrap_or(&[]), host_rounds.get(&key).map(Vec::as_slice).unwrap_or(&[]));
                let (med, worst) = ratio_stats(lv, hv).ok_or(format!("{bench}/{name}: not measured with the host C library"))?;
                let lim = limit_for(limits, cpu, bench, name);
                let verdict = match lim {
                    // FALLBACK-CYCLES: decided after the counted run, on cycles; the ns verdict is advisory here.
                    _ if cycle_cpu => {
                        j.pending.push((bench.to_string(), name.to_string(), med, worst));
                        "advisory (decided on cycles below)".to_string()
                    }
                    None => {
                        j.ungated += 1;
                        "not gated".to_string()
                    }
                    Some(l) if med > l.limit => match l.status {
                        Status::Gate => {
                            j.failures.push(format!("{bench}/{name}: median ratio {med:.3} exceeds the limit {:.3} (worst {worst:.2}; {})", l.limit, l.why));
                            "FAIL".to_string()
                        }
                        Status::KnownRegression => {
                            j.known.push(format!("{bench}/{name}: median ratio {med:.3} exceeds the limit {:.3} (worst {worst:.2}): known regression, PERF-REGRESS ({})", l.limit, l.why));
                            "FAIL (known regression, PERF-REGRESS)".to_string()
                        }
                    },
                    Some(_) => "ok".to_string(),
                };
                let miss = med > target;
                j.target_misses += usize::from(miss);
                println!(
                    "  {bench}/{name}: median {med:.3} worst {worst:.2} limit {} {verdict}{}",
                    lim.map_or("-".to_string(), |l| format!("{:.3}", l.limit)),
                    if miss { format!(" (target {target} missed)") } else { String::new() }
                );
                j.out_tsv.push_str(&format!(
                    "{cpu}\t{bench}\t{name}\t{:.2}\t{:.2}\t{med:.3}\t{worst:.3}\t{}\t{verdict}\n",
                    stats(hv).0,
                    stats(lv).0,
                    lim.map_or("-".to_string(), |l| format!("{:.3}", l.limit))
                ));
                continue;
            }
            other => return Err(format!("{bench}/{name}: unknown rule `{other}`")),
        };
        if got > limit {
            j.failures.push(format!("{bench}/{name}: {got:.2} ns exceeds {what}"));
        }
    }
    Ok(j)
}

/// What a counted run is checked against (`counted_failures`).
pub(super) struct CountCheck<'a> {
    pub(super) limits: &'a [InstrLimit],
    pub(super) cpu: &'a str,
    /// The selected budget rows (after `--only`, `--rows`, `--affected`).
    pub(super) selected: &'a std::collections::BTreeSet<(String, String)>,
    /// The benches the counted run covered.
    pub(super) counted: &'a [&'a str],
    /// `Some(the row filter)` when counters were asked for: an empty table is then a failure (`check_counted`).
    pub(super) filter: Option<&'a str>,
    pub(super) counters_only: bool,
}

/// The checks of a counted run (`counted_failures`): its failures, how many instruction limits were checked, how
/// many limited rows the COUNT-SPREAD test covered and how many of them failed it.
#[derive(Debug, Default)]
pub(super) struct CountVerdict {
    pub(super) failures: Vec<String>,
    pub(super) limited: usize,
    pub(super) spread_rows: usize,
    pub(super) spread: usize,
}

/// CI-INSTR-COUNTED-PATH: the checks of a counted run, the same for a timed run and for `--counters-only` (which
/// until then checked only a non-empty table and COUNT-SPREAD, never the instruction limits): an empty table when
/// counters were asked for (`check_counted`), the instruction limits of the selected rows of the counted benches
/// (`check_instr_limits`, INSTR-REGRESS), and COUNT-SPREAD over the selected limited rows, with `--counters-only`
/// also over every counted limited row (its repeat test, BUILD-REPRODUCIBLE-PATHS, covers rows without a budget row).
pub(super) fn counted_failures(c: &Counted, k: &CountCheck) -> CountVerdict {
    let mut v = CountVerdict::default();
    if let Some(filter) = k.filter
        && let Err(e) = check_counted(c.rows, filter) {
            v.failures.push(e);
        }
    v.limited = k.limits.iter().filter(|l| l.applies(k.cpu) && k.counted.contains(&l.bench.as_str()) && k.selected.contains(&(l.bench.clone(), l.row.clone()))).count();
    v.failures.extend(check_instr_limits(k.limits, k.cpu, &c.instr, k.selected, k.counted));
    let mut spread_rows = k.selected.clone();
    if k.counters_only {
        spread_rows.extend(c.instr_range.keys().cloned());
    }
    v.spread_rows = k.limits.iter().filter(|l| l.applies(k.cpu) && spread_rows.contains(&(l.bench.clone(), l.row.clone())) && c.instr_range.contains_key(&(l.bench.clone(), l.row.clone()))).count();
    let spread = check_count_spread(k.limits, k.cpu, &c.instr_range, &spread_rows);
    v.spread = spread.len();
    v.failures.extend(spread);
    v
}

/// The line of a bench run whose checks all passed. A run that timed every selected bench says `all N budgets met`
/// as before; one that timed fewer (`--counters-only`, `--time-only`) names what it checked and what it did not time,
/// and never counts an untimed row as met. Both match `^bench: all .* budgets met` (the CI instr check's success line).
pub(super) fn met_line(benches: &[&str], timed: &[&str], timed_rows: usize, untimed_rows: usize, limited: usize, partial: bool) -> String {
    let partial = if partial { " (PARTIAL BENCH: the selected benchmarks only; not a merge bench)" } else { "" };
    if timed.len() == benches.len() {
        return format!("bench: all {} budgets met{partial}", timed_rows + untimed_rows);
    }
    let untimed: Vec<&str> = benches.iter().copied().filter(|b| !timed.contains(b)).collect();
    format!(
        "bench: all checked budgets met: {timed_rows} timed rows ({}), {limited} instruction limits; {untimed_rows} rows of {} not timed (--counters-only: their time budgets are the merge bench's){partial}",
        if timed.is_empty() { "no bench timed".to_string() } else { timed.join(", ") },
        untimed.join(", ")
    )
}
