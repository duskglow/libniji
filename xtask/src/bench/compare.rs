//! `cargo xtask bench --compare`: libniji against the host C library, row by row, and its table.

use super::*;

/// The file in `target/niji-v3` that says how the v3 archive was laid out ([`v3_layout`]); the bench output
/// prints it as `niji_v3 layout: ...` (ruling #5463).
pub(super) const V3_LAYOUT: &str = "layout.txt";

/// Whether this host runs x86-64-v3 code (the psABI's v3 level: AVX, AVX2, BMI1, BMI2, F16C, FMA, LZCNT, MOVBE,
/// XSAVE, on top of v2's CMPXCHG16B, POPCNT, SSE3, SSSE3, SSE4.1, SSE4.2).
pub(super) fn host_runs_v3() -> bool {
    #[cfg(target_arch = "x86_64")]
    {
        std::arch::is_x86_feature_detected!("avx")
            && std::arch::is_x86_feature_detected!("avx2")
            && std::arch::is_x86_feature_detected!("bmi1")
            && std::arch::is_x86_feature_detected!("bmi2")
            && std::arch::is_x86_feature_detected!("f16c")
            && std::arch::is_x86_feature_detected!("fma")
            && std::arch::is_x86_feature_detected!("lzcnt")
            && std::arch::is_x86_feature_detected!("movbe")
            && std::arch::is_x86_feature_detected!("xsave")
            && std::arch::is_x86_feature_detected!("cmpxchg16b")
            && std::arch::is_x86_feature_detected!("popcnt")
            && std::arch::is_x86_feature_detected!("sse4.2")
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        false
    }
}

/// Ruling #5463 (LAYOUT-DELETE-LISTS): the layout of the v3 measurement build, and the line that says so. Traced
/// like every product (timing measures the layout that ships); only when this host cannot run x86-64-v3 code (the
/// tracer must execute the probes linked against the v3 archive) ungrouped, in so many words.
pub(super) fn v3_layout(runs_v3: bool) -> (crate::hotlists::Layout, &'static str) {
    if runs_v3 {
        (crate::hotlists::Layout::Traced, "traced (grouped from a trace of this v3 build, like every product)")
    } else {
        (crate::hotlists::Layout::Ungrouped, "UNGROUPED: this build host cannot run x86-64-v3 code, so the v3 build cannot be traced; its start-up rows measure an ungrouped layout, not the one that ships")
    }
}

pub fn compare(root: &Path, args: &[String]) -> Result<(), String> {
    let CompareArgs { runs, names, v3, sorted, counters, build_only, no_build, tunables, rows: row_items } = parse_compare_args(args)?;
    set_tunables(tunables)?;
    let dir = root.join("bench/c");
    check_bench_names(&names, &c_bench_names(&dir), &dir)?;
    // XTASK-BENCH-COMPARE-STAGED: like the plain `--no-build` run, a staged tree's products are checked by hash first.
    let staged = if no_build { crate::benchstage::load_verified(root)? } else { None };
    COMPARE_NO_BUILD.store(no_build, std::sync::atomic::Ordering::Relaxed);
    // Measurements always use the shipped profile (fat LTO), never the fast test profile.
    if !no_build {
        crate::so::run_so_as(root, crate::so::Profile::Release)?;
    }
    if v3 && !no_build {
        let out = root.join("target/niji-v3");
        fs::create_dir_all(&out).map_err(|e| e.to_string())?;
        // Ruling #5463: the v3 build is traced like every product, so timing measures the layout that ships;
        // ungrouped only where this host cannot run x86-64-v3 code (the tracer runs the probes), said below.
        let (layout, why) = v3_layout(host_runs_v3());
        fs::write(out.join(V3_LAYOUT), format!("{why}\n")).map_err(|e| format!("{}: {e}", out.join(V3_LAYOUT).display()))?;
        // Own product dir and output dir: a v3 archive never lands in target/product or target/niji,
        // whose `.profile` marker describes the baseline products.
        crate::so::build_archive(root, &root.join("target/product-v3"), &out.join("libc.a"), Some("-Ctarget-cpu=x86-64-v3"), crate::so::Profile::Release, layout)?;
    }
    let cpu = cpu_model();
    println!("machine: {}, {cpu}, kernel {}, {} (host C library)", first_line("hostname", &[]), first_line("uname", &["-r"]), first_line("ldd", &["--version"]));
    println!("tunables: GLIBC_TUNABLES={} (both sides)", TUNABLES.get().map_or("(unset)", String::as_str));
    if v3 {
        let why = fs::read_to_string(root.join("target/niji-v3").join(V3_LAYOUT)).unwrap_or_else(|_| "not recorded (a v3 archive built before LAYOUT-DELETE-LISTS)".into());
        println!("niji_v3 layout: {}", why.trim_end());
    }
    if let Some(m) = &staged {
        println!("{}", crate::benchstage::header(m));
    }
    println!("method: {runs} rounds after a discarded warm-up round, the builds alternating; each value is the program's best of 7 rounds (cold rows: median of 31 processes)");
    // Index 0 is libniji (static), 1 the reference (glibc dynamic), 2 glibc static, 3 libniji dynamic
    // (`COMPARE_COLS`); the order is the column order.
    let mut builds = vec![(Build::Niji, "niji"), (Build::HostDynamic, "glibc_dyn"), (Build::HostStatic, "glibc_static"), (Build::NijiDynamic, "niji_dyn")];
    if v3 {
        builds.push((Build::NijiV3, "niji_v3"));
    }
    if sorted {
        builds.push((Build::NijiSorted, "niji_sorted"));
    }
    let mut measure = measure_header();
    // XTASK-BENCH-OUTPUTS: `--counters` writes counters.tsv (this run's rows only) and counters-<bench>.tsv.
    let (mut ctr_lines, mut ctr_benches): (Vec<(String, String)>, Vec<&str>) = (Vec::new(), Vec::new());
    if counters && !build_only {
        // emptied first: a run failing before its first bench is counted leaves no earlier run's rows in it
        write_counters(&out_dir(root)?, &[], &[])?;
    }
    for name in &names {
        let mut exes: Vec<Option<std::path::PathBuf>> = Vec::new();
        for (b, _) in &builds {
            match c_build(root, name, *b) {
                Ok(e) if *b == Build::NijiDynamic && no_build => match dynamic_unrunnable(&e) {
                    Some(why) => {
                        eprintln!("{name}: the libniji dynamic build cannot run here, its column is left empty: {why}");
                        exes.push(None);
                    }
                    None => exes.push(Some(e)),
                },
                Ok(e) => exes.push(Some(e)),
                Err(e) if *b == Build::HostStatic => {
                    eprintln!("{name}: no static host build: {e}");
                    exes.push(None);
                }
                // A tree a `--build-only` run made before the libniji dynamic build existed, or the libm bench
                // (`c_build`): its column is left empty, said. Otherwise a build or run failure is an error like the
                // static one's.
                Err(e) if *b == Build::NijiDynamic && (no_build || uses_libm(name)) => {
                    eprintln!("{name}: no libniji dynamic build, its column is left empty: {e}");
                    exes.push(None);
                }
                Err(e) => return Err(e),
            }
        }
        if build_only {
            println!("{name}: built, not measured (--build-only)");
            continue;
        }
        if let Some(Some(e)) = builds.iter().position(|(b, _)| *b == Build::NijiDynamic).and_then(|k| exes.get(k)) {
            prove_loader(root, e).map_err(|e| format!("{name}: {e}"))?;
        }
        // XTASK-BENCH-ROWS-BASE: `--rows` becomes one CBENCH_ROWS list, the same for every build (`compare_command`).
        let mut all_rows: Option<Vec<String>> = None;
        let selected: Option<Vec<String>> = if row_items.is_empty() {
            None
        } else {
            let pats = compare_row_patterns(name, &names, &row_items)?;
            if pats.iter().any(|p| is_glob(p)) {
                let niji = exes[0].as_ref().ok_or_else(|| format!("{name}: no libniji build"))?;
                all_rows = Some(listed_rows(name, niji)?);
            }
            let sel = resolve_row_patterns(name, &pats, all_rows.as_deref())?;
            println!("{name}: --rows: CBENCH_ROWS={} (every build)", sel.join(","));
            Some(sel)
        };
        let row_env = selected.as_ref().map(|v| v.join(","));
        let mut order: Vec<String> = Vec::new();
        let mut values: Vec<BTreeMap<String, Vec<f64>>> = vec![BTreeMap::new(); builds.len()];
        for round in 0..=runs {
            for (k, (b, _)) in builds.iter().enumerate() {
                let Some(exe) = exes[k].clone() else { continue };
                let out = bench_output(&mut compare_command(name, &exe, row_env.as_deref())).map_err(|e| format!("{name}: {e}"))?;
                if !out.status.success() {
                    let why = String::from_utf8_lossy(&out.stderr).trim().to_string();
                    if *b == Build::HostStatic {
                        eprintln!("{name}: the static host build fails ({why}); its column is left empty");
                        exes[k] = None;
                        values[k].clear();
                        continue;
                    }
                    return Err(format!("{} failed:\n{why}", exe.display()));
                }
                if round == 0 {
                    // The warm-up of the libniji build proves every selected row exists (a typo is an error, never an empty table).
                    if let (Some(sel), Build::Niji) = (&selected, *b) {
                        let printed: Vec<String> = parse_rows(name, &out.stdout)?.into_iter().map(|(r, _)| r).collect();
                        let missing: Vec<String> = sel.iter().filter(|r| !printed.contains(r)).cloned().collect();
                        if !missing.is_empty() {
                            let all = match all_rows.take() {
                                Some(a) => a,
                                None => listed_rows(name, &exe)?,
                            };
                            return Err(unknown_rows_error(name, &missing, &all));
                        }
                    }
                    continue;
                }
                for (row, v) in parse_rows(name, &out.stdout)? {
                    if *b == Build::Niji && !order.contains(&row) {
                        order.push(row.clone());
                    }
                    values[k].entry(row).or_default().push(v);
                }
            }
        }
        let mut ctr: Vec<BTreeMap<String, [f64; 6]>> = vec![BTreeMap::new(); builds.len()];
        if counters {
            for (k, exe) in exes.iter().enumerate() {
                let Some(exe) = exe else { continue };
                let out = bench_output(compare_command(name, exe, row_env.as_deref()).env("CBENCH_COUNTERS", "1")).map_err(|e| format!("{name}: {e}"))?;
                if out.status.success() {
                    ctr[k] = parse_counters(&out.stderr);
                }
            }
        }
        if let Some(sel) = &selected {
            // A row a bench prints outside its MEASURE filter (cold-start or `put` rows) is not what was asked for.
            let extra: Vec<&String> = order.iter().filter(|r| !sel.contains(r)).collect();
            if !extra.is_empty() {
                println!("{name}: --rows: printed outside the filter and left out of the table: {}", extra.iter().map(|r| r.as_str()).collect::<Vec<_>>().join(", "));
            }
            order.retain(|r| sel.contains(r));
        }
        let cell = |k: usize, row: &str| values[k].get(row).filter(|v| !v.is_empty()).map(|v| stats(v));
        let mut tsv = String::from(COMPARE_TSV_HEADER);
        println!("\n{name}: ns per operation, median (min-max) over {runs} rounds\n");
        print!("{}", compare_table_head(counters));
        let col = |b: Build| builds.iter().position(|(x, _)| *x == b);
        let nd = col(Build::NijiDynamic);
        for row in &order {
            let (l, h) = (cell(0, row), cell(1, row));
            let cells = CompareCells { glibc_dyn: h, niji: l, niji_dyn: nd.and_then(|k| cell(k, row)), glibc_static: cell(2, row) };
            let instr = counters.then(|| (ctr[0].get(row), ctr[1].get(row), nd.and_then(|k| ctr[k].get(row))));
            println!("{}", compare_table_line(row, &cells, instr));
            tsv.push_str(&compare_tsv_line(row, &cells));
            if counters
                && let (Some(lc), Some(gc)) = (ctr[0].get(row), ctr[1].get(row)) {
                    let ns = match (l, h) {
                        (Some((lm, ..)), Some((hm, ..))) if hm > 0.0 => Some(lm / hm),
                        _ => None,
                    };
                    // one counted run per side here: no spread, no sanity flags
                    ctr_lines.push((name.clone(), counters_line(name, row, ns, lc, gc, "-", "")));
                }
            // measure.tsv: ratios of medians to glibc dynamic, counter ratios on both pairings.
            let med = |k: Option<usize>| k.and_then(|k| cell(k, row)).map(|(m, ..)| m);
            let host = med(Some(1));
            let r = |k: Option<usize>| match (med(k), host) {
                (Some(x), Some(hm)) if hm > 0.0 => format!("{:.3}", x / hm),
                _ => "-".into(),
            };
            let c = |k: usize| ctr[k].get(row).copied();
            let instr = |k: usize| c(k).map(|v| v[0]).filter(|&v| v > 0.0);
            let ipc = |k: usize| c(k).filter(|v| v[0] > 0.0 && v[1] > 0.0).map(|v| v[0] / v[1]);
            let q = |a: Option<f64>, b: Option<f64>| match (a, b) {
                (Some(a), Some(b)) if b > 0.0 => format!("{:.3}", a / b),
                _ => "-".into(),
            };
            measure.push_str(&format!(
                "{name}\t{row}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                host.map_or("-".into(), |v| format!("{v:.2}")),
                r(Some(0)),
                r(nd),
                r(col(Build::HostStatic)),
                r(col(Build::NijiV3)),
                r(col(Build::NijiSorted)),
                q(instr(0), col(Build::HostStatic).and_then(instr)),
                q(ipc(0), col(Build::HostStatic).and_then(ipc)),
                q(instr(0), instr(1)),
                q(ipc(0), ipc(1)),
            ));
            // Fixed schema (47 columns): a group for a build this run did not make is "-" throughout.
            for label in MEASURE_GROUPS {
                let Some(k) = builds.iter().position(|(_, l)| *l == label) else {
                    measure.push_str("\t-\t-\t-\t-\t-\t-\t-");
                    continue;
                };
                let f = |v: f64, p: usize| if v < 0.0 { "-".to_string() } else { format!("{v:.p$}") };
                measure.push_str(&format!("\t{}", med(Some(k)).map_or("-".into(), |v| format!("{v:.2}"))));
                match c(k) {
                    Some(v) => measure.push_str(&format!(
                        "\t{}\t{}\t{}\t{}\t{}\t{}",
                        f(v[0], 1),
                        f(v[1], 1),
                        ipc(k).map_or("-".into(), |x| format!("{x:.3}")),
                        f(v[2], 3),
                        f(v[3], 3),
                        f(v[4], 1)
                    )),
                    None => measure.push_str("\t-\t-\t-\t-\t-\t-"),
                }
            }
            measure.push('\n');
        }
        let path = out_dir(root)?.join(format!("{name}.compare.tsv"));
        fs::write(&path, tsv).map_err(|e| format!("{}: {e}", path.display()))?;
        if counters {
            ctr_benches.push(name);
            write_counters(&out_dir(root)?, &ctr_benches, &ctr_lines)?;
        }
        // After EACH bench (an overrun of a booking keeps what was measured); the file holds every bench so far.
        flush_measure(root, &measure)?;
    }
    let path = flush_measure(root, &measure)?;
    println!("\ncompare: all columns in {}", path.display());
    Ok(())
}

/// BENCH-COMPARE-LIBC: one row of the `--compare` table, each cell the (median, min, max) of one build's rounds.
#[derive(Clone, Copy, Default)]
pub(super) struct CompareCells {
    pub(super) glibc_dyn: Option<(f64, f64, f64)>,
    pub(super) niji: Option<(f64, f64, f64)>,
    pub(super) niji_dyn: Option<(f64, f64, f64)>,
    pub(super) glibc_static: Option<(f64, f64, f64)>,
}

/// The columns of `<bench>.compare.tsv`: the libniji dynamic ones are appended, so readers of the earlier eleven
/// columns are unchanged. `ratio` is libniji (static) and `niji_dyn_ratio` libniji (dynamic), each over glibc
/// (dynamic), the medians'.
pub(super) const COMPARE_TSV_HEADER: &str = "row\thost_median\thost_min\thost_max\tniji_median\tniji_min\tniji_max\tratio\thost_static_median\thost_static_min\thost_static_max\tniji_dyn_median\tniji_dyn_min\tniji_dyn_max\tniji_dyn_ratio\n";

/// The ratio of the medians `a / b` with two decimals, `-` when either is missing.
pub(super) fn median_ratio(a: Option<(f64, f64, f64)>, b: Option<(f64, f64, f64)>) -> String {
    match (a, b) {
        (Some((am, ..)), Some((bm, ..))) if bm > 0.0 => format!("{:.2}", am / bm),
        _ => "-".into(),
    }
}

/// The Markdown header (two lines) of the `--compare` table.
pub(super) fn compare_table_head(counters: bool) -> String {
    let (mut h, mut r) = ("| Row | glibc (dynamic) | libniji | Ratio | libniji (dynamic) | Ratio (dynamic) | glibc (static) |".to_string(), "|---|---:|---:|---:|---:|---:|---:|".to_string());
    if counters {
        h.push_str(" instr/op libniji | instr/op glibc | instr ratio | instr/op libniji (dynamic) | instr ratio (dynamic) |");
        r.push_str("---:|---:|---:|---:|---:|");
    }
    format!("{h}\n{r}\n")
}

/// The counters of one row: libniji (static), glibc (dynamic), libniji (dynamic).
pub(super) type RowCounters<'a> = (Option<&'a [f64; 6]>, Option<&'a [f64; 6]>, Option<&'a [f64; 6]>);

/// One Markdown line of the `--compare` table; `instr`: the counters of libniji (static), glibc (dynamic) and
/// libniji (dynamic), with `--counters`.
pub(super) fn compare_table_line(row: &str, c: &CompareCells, instr: Option<RowCounters>) -> String {
    let fmt = |c: Option<(f64, f64, f64)>| c.map_or("-".to_string(), |(m, lo, hi)| format!("{m:.2} ({lo:.2}-{hi:.2})"));
    let mut line = format!("| `{row}` | {} | {} | {} | {} | {} | {} |", fmt(c.glibc_dyn), fmt(c.niji), median_ratio(c.niji, c.glibc_dyn), fmt(c.niji_dyn), median_ratio(c.niji_dyn, c.glibc_dyn), fmt(c.glibc_static));
    if let Some((l, g, d)) = instr {
        // the dynamic pair's cells without a second glibc count
        let dyn_cells = instr_cells(d, g);
        let mut it = dyn_cells.split(" | ");
        let (dn, dr) = (it.next().unwrap_or("-"), it.nth(1).unwrap_or("-"));
        line.push_str(&format!(" {} | {dn} | {dr} |", instr_cells(l, g)));
    }
    line
}

/// One line of `<bench>.compare.tsv` (`COMPARE_TSV_HEADER`).
pub(super) fn compare_tsv_line(row: &str, c: &CompareCells) -> String {
    let num = |c: Option<(f64, f64, f64)>| c.map_or("\t\t".to_string(), |(m, lo, hi)| format!("{m:.2}\t{lo:.2}\t{hi:.2}"));
    format!("{row}\t{}\t{}\t{}\t{}\t{}\t{}\n", num(c.glibc_dyn), num(c.niji), median_ratio(c.niji, c.glibc_dyn), num(c.glibc_static), num(c.niji_dyn), median_ratio(c.niji_dyn, c.glibc_dyn))
}

/// The build groups of `measure.tsv`, in column order (bench/parity-measure.tsv has the same 47 columns).
pub(super) const MEASURE_GROUPS: [&str; 5] = ["niji", "glibc_dyn", "glibc_static", "niji_v3", "niji_sorted"];

/// The header of `measure.tsv`: 12 leading columns, then seven per build group; always the same, whatever flags ran.
pub(super) fn measure_header() -> String {
    let mut h = String::from("bench\trow\tglibc_dyn_ns\tniji_static_ratio\tniji_dyn_ratio\tglibc_static_ratio\tv3_ratio\tsorted_ratio\tinstr_ratio_ss\tipc_ratio_ss\tinstr_ratio_sd\tipc_ratio_sd");
    for l in MEASURE_GROUPS {
        h.push_str(&format!("\t{l}_ns\t{l}_instr\t{l}_cycles\t{l}_ipc\t{l}_brmiss\t{l}_l1dmiss\t{l}_instr_user"));
    }
    h.push('\n');
    h
}
