//! Which rows run: tunables, the row environment, row selection and the arguments of `--compare`.

use super::*;

/// `--tunables <value>` (BENCH-TUNABLES): the `GLIBC_TUNABLES` value both sides of the comparison run with.
pub(super) static TUNABLES: std::sync::OnceLock<String> = std::sync::OnceLock::new();

/// D-X.39 (XTASK-BENCH-TUNABLES-AND-MATHTOOLS): the `GLIBC_TUNABLES` value a bench run uses: `--tunables <value>`,
/// else the caller's own non-empty `GLIBC_TUNABLES` (a `GLIBC_TUNABLES=... cargo xtask bench` measured the default
/// level on both sides while it looked like a forced one). Both given and different, or a caller value that is not
/// UTF-8: an error, never a silent choice.
pub(super) fn resolve_tunables(option: Option<String>, caller: Option<std::ffi::OsString>) -> Result<Option<String>, String> {
    let caller = match caller.filter(|v| !v.is_empty()) {
        Some(v) => Some(v.into_string().map_err(|v| format!("bench: the caller's GLIBC_TUNABLES={v:?} is not UTF-8; pass the value with --tunables"))?),
        None => None,
    };
    match (option, caller) {
        (Some(o), Some(c)) if o != c => Err(format!("bench: --tunables {o} and the caller's GLIBC_TUNABLES={c} differ; give one value (both sides run with it)")),
        (Some(o), _) => Ok(Some(o)),
        (None, c) => Ok(c),
    }
}

/// Sets `TUNABLES` from `--tunables` and the caller's environment (`resolve_tunables`).
pub(super) fn set_tunables(option: Option<String>) -> Result<(), String> {
    if let Some(v) = resolve_tunables(option, std::env::var_os("GLIBC_TUNABLES"))? {
        let _ = TUNABLES.set(v);
    }
    Ok(())
}

/// `c` with the resolved `GLIBC_TUNABLES` value set, when there is one.
pub(super) fn with_tunables(mut c: Command) -> Command {
    if let Some(t) = TUNABLES.get() {
        c.env("GLIBC_TUNABLES", t);
    }
    c
}

/// Per C benchmark, the `CBENCH_ROWS` list of a targeted bench (absent: the binary runs every row).
pub(super) static ROW_ENV: std::sync::OnceLock<BTreeMap<String, String>> = std::sync::OnceLock::new();

/// Where `--build-only --affected` leaves the row selection for the measuring `--no-build --affected` run (the
/// remote-build route copies target/niji to the timing host).
pub(super) const AFFECTED_ROWS: &str = "target/niji/bench/affected-rows.tsv";

/// The `CBENCH_ROWS` list per C binary: the kept rows, plus the base of every kept `ratio_to` row (often an
/// output row with no budget line, so it is not in `kept`). Binaries that run every row get no list.
pub(super) fn row_env(per: &mut BTreeMap<String, (usize, Vec<String>)>, kept: &[Vec<&str>]) -> BTreeMap<String, String> {
    for x in kept {
        let e = &mut per.entry(x[0].to_string()).or_default().1;
        e.push(x[1].to_string());
        // A `ratio_to` row needs its base measured in the same run (often an output row with no budget line).
        if x.get(2) == Some(&"ratio_to")
            && let Some((_, base)) = x.get(3).and_then(|b| b.split_once('x'))
                && !e.iter().any(|r| r == base) {
                    e.push(base.to_string());
                }
    }
    per.iter().filter(|(b, (n, k))| b.starts_with("cbench_") && !k.is_empty() && k.len() < *n).map(|(b, (_, k))| (b.clone(), k.join(","))).collect()
}

/// A targeted bench: keep the budget rows of `sel` (plus every row of a Rust bench with a selected row: those
/// binaries cannot skip rows), set the C binaries' row lists, and say what runs. `strict` (`--rows`,
/// `--rows-file`): every name must be a row (a typo is an error); `--affected` intersects with `--only`.
pub(super) fn select_rows<'a>(rows: Vec<Vec<&'a str>>, sel: &std::collections::BTreeSet<(String, String)>, strict: bool) -> Result<Vec<Vec<&'a str>>, String> {
    for (b, r) in sel.iter().filter(|_| strict) {
        if !rows.iter().any(|x| x.first() == Some(&b.as_str()) && x.get(1) == Some(&r.as_str())) {
            return Err(format!("bench: row `{b}/{r}` is not a row of bench/budgets.tsv (or not in --only)"));
        }
    }
    let rust: std::collections::BTreeSet<String> = sel.iter().filter(|(b, _)| !b.starts_with("cbench_")).map(|(b, _)| b.clone()).collect();
    let total = rows.len();
    let mut per: BTreeMap<String, (usize, Vec<String>)> = BTreeMap::new();
    for x in &rows {
        per.entry(x[0].to_string()).or_default().0 += 1;
    }
    let kept: Vec<Vec<&str>> = rows.into_iter().filter(|x| rust.contains(x[0]) || sel.contains(&(x[0].to_string(), x[1].to_string()))).collect();
    let env = row_env(&mut per, &kept);
    let bins = per.values().filter(|(_, k)| !k.is_empty()).count();
    println!("bench: TARGETED BENCH (not a merge bench): {} of {total} rows in {bins} binaries; the full `cargo xtask bench` stays the merge bench", kept.len());
    let _ = ROW_ENV.set(env);
    Ok(kept)
}

/// The `name<TAB>ns` lines of a benchmark's output, in order.
pub(crate) fn parse_rows(bench: &str, stdout: &[u8]) -> Result<Vec<(String, f64)>, String> {
    let mut rows = Vec::new();
    for line in String::from_utf8_lossy(stdout).lines() {
        if let Some((name, ns)) = line.split_once('\t') {
            let v: f64 = ns.trim().parse().map_err(|_| format!("{bench}: bad line `{line}`"))?;
            rows.push((name.to_string(), v));
        }
    }
    Ok(rows)
}

/// The median, minimum and maximum of `v` (not empty).
pub(crate) fn stats(v: &[f64]) -> (f64, f64, f64) {
    let mut s = v.to_vec();
    s.sort_by(f64::total_cmp);
    let mid = s.len() / 2;
    let median = if s.len() % 2 == 1 { s[mid] } else { (s[mid - 1] + s[mid]) / 2.0 };
    (median, s[0], s[s.len() - 1])
}

/// The first line of a command's output, or `?`.
pub(super) fn first_line(cmd: &str, args: &[&str]) -> String {
    Command::new(cmd)
        .args(args)
        .output()
        .ok()
        .and_then(|o| String::from_utf8_lossy(&o.stdout).lines().next().map(str::to_string))
        .unwrap_or_else(|| "?".into())
}

/// `--only a,b`: keep the budget rows of the named benchmarks (every name must have rows, so a typo
/// is an error, not an empty run that "passes"). A `ratio_to` row names a row of its own benchmark,
/// so a benchmark's rows are always kept whole.
pub(super) fn select_only<'a>(rows: Vec<Vec<&'a str>>, names: &[String]) -> Result<Vec<Vec<&'a str>>, String> {
    if names.is_empty() {
        return Err("bench: --only needs at least one benchmark name".into());
    }
    for n in names {
        if !rows.iter().any(|r| r.first() == Some(&n.as_str())) {
            let mut known: Vec<&str> = rows.iter().filter_map(|r| r.first().copied()).collect();
            known.dedup();
            return Err(format!("bench: --only: `{n}` has no rows in bench/budgets.tsv (known: {})", known.join(", ")));
        }
    }
    Ok(rows.into_iter().filter(|r| r.first().is_some_and(|b| names.iter().any(|n| n == b))).collect())
}

/// A positional benchmark name: one starting with `-` is a mistyped flag, never a file name.
pub(super) fn positional_name(n: &str) -> Result<String, String> {
    if n.starts_with('-') {
        return Err(format!("unknown option {n}: benchmark names are positional (`--compare cbench_opt`) or `--only a,b`"));
    }
    Ok(n.to_string())
}

/// The bench names: the stems of the `*.c` files in `bench/c` (sorted).
pub(super) fn c_bench_names(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter_map(|f| f.strip_suffix(".c").map(str::to_string))
        .collect();
    v.sort();
    v
}

/// XTASK-BENCH-NAMES: every positional name of `--compare` must be a bench file, checked before anything is
/// built (a row or function name such as `exp` used to become `bench/c/exp.c` and fail in cc1 after the product build).
/// XTASK-BENCH-COMPARE-STAGED: the message names `dir` (where the names were looked for) and says so when it holds none.
pub(super) fn check_bench_names(names: &[String], valid: &[String], dir: &Path) -> Result<(), String> {
    for n in names {
        if !valid.iter().any(|v| v == n) {
            let found = if valid.is_empty() {
                format!("{} holds no *.c file (is this the tree you meant?)", dir.display())
            } else {
                format!("Valid names (the *.c files in {}): {}", dir.display(), valid.join(", "))
            };
            return Err(format!(
                "bench --compare: `{n}` is not a benchmark (no bench/c/{n}.c). {found}. A row or function name does not belong here: \
                 --compare takes bench names only, positionally or as `--only a,b`, and accepts --runs N, --v3, --sorted, --counters, --tunables V, \
                 --build-only, --no-build, and `--rows <row>,<bench>/<row>,<glob>` to time only some rows (XTASK-BENCH-ROWS-BASE)"
            ));
        }
    }
    Ok(())
}

/// The value of `--only`: a comma list of benchmark names (the same meaning as in a normal run).
pub(super) fn only_list(v: Option<&str>) -> Result<Vec<String>, String> {
    let v = v.ok_or("--only needs a comma list of bench names")?;
    let list = v.split(',').filter(|n| !n.is_empty()).map(positional_name).collect::<Result<Vec<_>, _>>()?;
    if list.is_empty() {
        return Err("--only needs a comma list of bench names".into());
    }
    Ok(list)
}

/// XTASK-BENCH-ROWS-BASE: the arguments of the base tree's `bench --stage` run: these, without `--base <ref>`, with
/// `--stage` writing `base_out`.
pub(super) fn base_args(args: &[String], base_out: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--base" => {
                it.next();
            }
            "--stage" => {
                it.next();
                out.push(a.clone());
                out.push(base_out.display().to_string());
            }
            _ => out.push(a.clone()),
        }
    }
    out
}

/// `cargo xtask bench --compare [--runs N] [--v3] [--sorted] [--counters] [--only a,b | <cbench>...]` (rule
/// P10 (9)): each named C benchmark (default `cbench_opt`) built against the products, the host C
/// library dynamically linked (the reference, as `benchmarks/progress.md` uses it) and statically
/// linked (the like-for-like pair of the static products), run alternately: one warm-up round
/// whose results are discarded, then N rounds (default 5). Prints, per row, the median, minimum
/// and maximum over the rounds of each build (each value is itself the program's own best of
/// rounds) and the ratio of the medians (libniji ÷ host, dynamic), as a Markdown table; writes the
/// same as TSV to `target/niji/bench/<name>.compare.tsv`. A host build that does not build or
/// fails (a static glibc cannot load everything) leaves its column empty. No budgets are checked.
///
/// Measurement columns (MEASURE-1; none of them is a product change): `--v3` adds the products'
/// archive built with `-Ctarget-cpu=x86-64-v3`; `--sorted` adds the libniji build linked with
/// `--sort-section=name` (the same code in another order: the code-layout effect); `--counters`
/// runs each build once more with `CBENCH_COUNTERS=1` (`bench/c/cbench_counters.h`: aggregate
/// hardware counters of the process per row, no sampling) and reports instructions, cycles, IPC,
/// branch and L1d misses per operation. All columns of all benchmarks go to
/// `target/niji/bench/measure.tsv`. BENCH-COMPARE-LIBC: libniji's `libc.so.6` is measured too, in the
/// `libniji (dynamic)` column, its ratio over glibc (dynamic) beside it (the like-for-like dynamic pair; the
/// `niji_dyn_ratio` column of `measure.tsv`): the program runs under libniji's own `ld-linux-x86-64.so.2`
/// (`Build::NijiDynamic`).
/// The options of `bench --compare`, parsed from the words after `bench` (flags may stand before or after
/// `--compare` and between bench names; a `-`word that is not a known flag is an error, never a bench name).
#[derive(Debug, Default, PartialEq)]
pub(super) struct CompareArgs {
    pub(super) runs: usize,
    pub(super) names: Vec<String>,
    pub(super) v3: bool,
    pub(super) sorted: bool,
    pub(super) counters: bool,
    pub(super) build_only: bool,
    pub(super) no_build: bool,
    pub(super) tunables: Option<String>,
    /// XTASK-BENCH-ROWS-BASE: `--rows` items (`row`, `bench/row`, or a glob of either); empty: every row.
    pub(super) rows: Vec<String>,
}

pub(super) fn parse_compare_args(args: &[String]) -> Result<CompareArgs, String> {
    let mut o = CompareArgs { runs: 5, ..Default::default() };
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--compare" => {}
            "--build-only" => o.build_only = true,
            "--no-build" => o.no_build = true,
            "--v3" => o.v3 = true,
            "--sorted" => o.sorted = true,
            "--counters" => o.counters = true,
            "--runs" => o.runs = it.next().and_then(|v| v.parse().ok()).filter(|&n| n > 0).ok_or("--runs needs a positive number")?,
            "--tunables" => {
                let v = it.next().ok_or("--tunables needs a GLIBC_TUNABLES value (for example glibc.cpu.hwcaps=-AVX2)")?;
                o.tunables = Some(v.clone());
            }
            "--only" => o.names.extend(only_list(it.next().map(String::as_str))?),
            "--rows" => {
                let v = it.next().filter(|v| !v.starts_with('-')).ok_or("--rows needs a comma list of rows (`memchr_16`, `cbench_memref/memchr_16` or a glob such as `memchr_16*`)")?;
                let before = o.rows.len();
                o.rows.extend(v.split(',').filter(|r| !r.is_empty()).map(str::to_string));
                if o.rows.len() == before {
                    return Err("--rows needs at least one row name".into());
                }
            }
            n => o.names.push(positional_name(n)?),
        }
    }
    if o.names.is_empty() {
        o.names.push("cbench_opt".into());
    }
    if !o.rows.is_empty() {
        for n in &o.names {
            compare_row_patterns(n, &o.names, &o.rows)?;
        }
    }
    Ok(o)
}

/// XTASK-BENCH-ROWS-BASE: the `--rows` patterns that apply to bench `name`: the unqualified items (every named
/// bench) and the `name/...` items. A `b/row` whose `b` is not a named bench, or a named bench no item applies to
/// (only qualified items, none for it), is an error: never a bench run whole or skipped silently.
pub(super) fn compare_row_patterns(name: &str, names: &[String], items: &[String]) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    for it in items {
        match it.split_once('/') {
            Some((b, _)) if !names.iter().any(|n| n == b) => {
                return Err(format!("--rows: `{it}` names bench `{b}`, which is not compared here (benches: {}); add it or drop the item", names.join(", ")));
            }
            Some((b, r)) if b == name => out.push(r.to_string()),
            Some(_) => {}
            None => out.push(it.clone()),
        }
    }
    if out.is_empty() {
        return Err(format!("--rows: no item selects a row of `{name}` (use `{name}/<row>` or an unqualified row name)"));
    }
    Ok(out)
}

/// A shell-style glob over a row name: `*` any run, `?` one character; anything else literal.
pub(super) fn glob_match(p: &[u8], s: &[u8]) -> bool {
    match p.split_first() {
        None => s.is_empty(),
        Some((b'*', rest)) => (0..=s.len()).any(|k| glob_match(rest, &s[k..])),
        Some((b'?', rest)) => !s.is_empty() && glob_match(rest, &s[1..]),
        Some((c, rest)) => s.first() == Some(c) && glob_match(rest, &s[1..]),
    }
}

pub(super) fn is_glob(p: &str) -> bool {
    p.contains(['*', '?'])
}

/// The rows a bench's patterns select, in the bench's own row order (`all`: the rows its libniji build prints
/// without a filter; needed only for globs, `None` otherwise). A glob matching nothing is an error listing `all`.
pub(super) fn resolve_row_patterns(name: &str, pats: &[String], all: Option<&[String]>) -> Result<Vec<String>, String> {
    let mut out: Vec<String> = Vec::new();
    for p in pats {
        if is_glob(p) {
            let all = all.ok_or_else(|| format!("{name}: --rows glob `{p}` needs the bench's row list"))?;
            let hit: Vec<&String> = all.iter().filter(|r| glob_match(p.as_bytes(), r.as_bytes())).collect();
            if hit.is_empty() {
                return Err(unknown_rows_error(name, std::slice::from_ref(p), all));
            }
            out.extend(hit.into_iter().filter(|r| !out.contains(r)).cloned().collect::<Vec<_>>());
        } else if !out.contains(p) {
            out.push(p.clone());
        }
    }
    if let Some(all) = all {
        out.sort_by_key(|r| all.iter().position(|a| a == r).unwrap_or(usize::MAX));
    }
    Ok(out)
}

/// The error for `--rows` names that are not rows of `name`, listing the rows the bench prints.
pub(super) fn unknown_rows_error(name: &str, bad: &[String], all: &[String]) -> String {
    let names = bad.iter().map(|b| format!("`{b}`")).collect::<Vec<_>>().join(", ");
    let verb = if bad.len() == 1 { "is" } else { "are" };
    format!("bench --compare --rows: {names} {verb} not a row of {name}; its rows (the libniji build, unfiltered): {}", all.join(", "))
}

/// The benchmark command of `--compare` (every build of the comparison goes through here, so a row filter is the
/// same `CBENCH_ROWS` value on each side).
pub(super) fn compare_command(name: &str, exe: &Path, rows: Option<&str>) -> Command {
    let mut c = c_command(name, exe);
    if let Some(list) = rows {
        c.env("CBENCH_ROWS", list);
    }
    c
}

/// The rows a bench's libniji build prints with no filter (one extra run: only for globs and the unknown-row error).
pub(super) fn listed_rows(name: &str, exe: &Path) -> Result<Vec<String>, String> {
    println!("{name}: --rows: one unfiltered run of the libniji build to list its rows");
    let out = bench_output(&mut compare_command(name, exe, None)).map_err(|e| format!("{name}: {e}"))?;
    if !out.status.success() {
        return Err(format!("{} failed:\n{}", exe.display(), String::from_utf8_lossy(&out.stderr).trim()));
    }
    Ok(parse_rows(name, &out.stdout)?.into_iter().map(|(r, _)| r).collect())
}
