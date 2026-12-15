//! `cargo xtask startup-pair --base <tree> [--head <tree>] [--runs N] [--rows a,b]` (STATIC-LAYOUT-FLIP,
//! D-X.148, owner ruling #7061): the static start-up rows of `bench/c/cbench_startup.c`, base against head, judged
//! at one read-only layout.
//!
//! A static program keeps the user's default linker layout (ruling #7061, option d), so its read-only data after
//! the text is one PT_LOAD or two by the text's size (D-X.143: 7 of 8 text pads split `cbench_startup`); each
//! extra segment costs every start one more mapping in the kernel (about 7.5k kernel instructions on a Zen 1
//! host). A change that only moves the text across that boundary moves the row by the mapping, not by its own
//! cost. This command links the bench program of both trees (the same command line as `cargo xtask bench`'s
//! libniji build), counts their read-only PT_LOADs after the text, and when the counts differ links both again
//! with the smallest text pad (a never-run `.text` object of k pages right after the start object, k = 1..16)
//! that makes them agree. It measures the unpadded pair (reported) and, on a flip, the padded pair (judged),
//! interleaved, `--runs` rounds (default 5), with `CBENCH_COUNTERS=1`, and prints `LAYOUT-FLIP` with the counts
//! and the pad. A user-mode row is WORSE when the head's median is above the base's maximum; a row counting
//! kernel instructions too (`startup_kinstr_c`) when it is above the base's maximum by more than
//! `KERNEL_SLACK` of the base's median (kernel counts move run to run by up to about 1%). Exit 1 on a WORSE
//! judged row. The pad exists only in these programs (`target/niji/bench/pair/`), never in a product.
//! Dynamic rows are not padded: libc.so.6 has one read-only segment at every text size (D-X.143).
//! STARTUP-PAIR-DETERMINISTIC (D-X.228): the judged rounds count children that exec with address-space
//! randomisation off (`CBENCH_STARTUP_ASLR=0`), so one program gives one user-mode count; randomised, memcpy and
//! memset counts follow the random stack and heap alignment and equal code read +23 by median. One randomised
//! unpadded pair (`CBENCH_STARTUP_ASLR=1`) is printed after it, reported and never judged.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::so::Profile;

/// The C benchmark whose static start-up rows this compares.
const BENCH: &str = "cbench_startup";
/// The counted start-up rows (`bench/c/cbench_startup.c`): user mode, and `startup_kinstr_c` with kernel mode.
const ROWS: &str = "startup_instr_c,startup_instr_setloc,startup_instr_printf,startup_instr_wctype,startup_kinstr_c";
/// The text pad's unit (one page) and the most units tried: a full turn of the 64 KiB read-only group bound.
pub const PAD_STEP: u64 = 0x1000;
pub const PAD_STEPS: u64 = 16;
/// How far above the base's maximum a kernel-mode row's head median may lie (fraction of the base's median).
pub const KERNEL_SLACK: f64 = 0.01;

/// The number of read-only (`R`) PT_LOADs after the last executable one, from `readelf -lW` text.
pub fn read_only_loads(phdrs: &str) -> Result<usize, String> {
    // `LOAD off vaddr paddr filesz memsz flags align`, the flags as separate words (`R E`).
    let flags: Vec<String> = phdrs
        .lines()
        .filter_map(|l| {
            let w: Vec<&str> = l.split_whitespace().collect();
            (w.first() == Some(&"LOAD") && w.len() >= 8).then(|| w[6..w.len() - 1].concat())
        })
        .collect();
    let text = flags.iter().rposition(|f| f.contains('E')).ok_or("no executable PT_LOAD")?;
    Ok(flags[text + 1..].iter().filter(|f| *f == "R").count())
}

/// The smallest pad (bytes, a multiple of [`PAD_STEP`], 0 first) at which `counts(pad)` gives the base and the
/// head the same read-only PT_LOAD count, with that count; `None` when no pad up to `PAD_STEPS` pages does.
pub fn matching_pad(mut counts: impl FnMut(u64) -> Result<(usize, usize), String>) -> Result<Option<(u64, usize)>, String> {
    for k in 0..=PAD_STEPS {
        let (b, h) = counts(k * PAD_STEP)?;
        if b == h {
            return Ok(Some((k * PAD_STEP, b)));
        }
    }
    Ok(None)
}

/// One row's verdict: is the head WORSE than the base (values: the program's best count per round)?
pub fn worse(base: &[f64], head: &[f64], kernel: bool) -> bool {
    if base.is_empty() || head.is_empty() {
        return false;
    }
    let (bmed, _, bmax) = crate::bench::stats(base);
    let (hmed, _, _) = crate::bench::stats(head);
    let allow = if kernel { bmax + KERNEL_SLACK * bmed } else { bmax };
    hmed > allow
}

/// One measured pair: per row, the base's and the head's values over the rounds, and whether the row counts
/// kernel mode too (its `ctr` line has no user-instructions field).
#[derive(Default)]
pub struct Pair {
    pub rows: BTreeMap<String, (Vec<f64>, Vec<f64>, bool)>,
}

/// The rows the ruling judges: the padded pair on a flip, else the unpadded one. Returns the WORSE rows.
pub fn judged_worse(unpadded: &Pair, padded: Option<&Pair>) -> Vec<String> {
    let p = padded.unwrap_or(unpadded);
    p.rows.iter().filter(|(_, (b, h, k))| worse(b, h, *k)).map(|(r, _)| r.clone()).collect()
}

/// Which profile built a set of products: `Some` when both sides share one, else the refusal (STARTUP-PAIR-PROFILE-CHECK).
/// A pair across profiles counts the profiles' codegen of untouched code, not the change: a release base against a
/// fast head of the same source read startup_instr_c +25 WORSE (SHADOW-PROBE-FROM-HASH-2, ruling #9814). A side
/// without a marker is refused too: what built it is unknown, so the pair could be across profiles.
pub fn same_profile(base: (&Path, Option<Profile>), head: (&Path, Option<Profile>)) -> Result<Profile, String> {
    let build = |tree: &Path, p: Profile| match p {
        Profile::Fast => format!("`cd {} && NIJI_FULL_PROFILE=0 cargo xtask so`", tree.display()),
        Profile::Release => format!("`cd {} && NIJI_FULL_PROFILE=1 cargo xtask so`", tree.display()),
    };
    match (base.1, head.1) {
        (Some(b), Some(h)) if b == h => Ok(b),
        (Some(b), Some(h)) => Err(format!(
            "startup-pair: PROFILE MISMATCH: the base {} was built with the {} profile, the head {} with the {} profile \
             (each products directory's .profile, written by `cargo xtask so`). A pair across profiles counts codegen, not \
             the change. Build the base in the head's profile: {}; or the head in the base's: {}. A base primed for \
             wl_prep (~/wl/src/<sha>) is built in the head's profile by default (--no-base-build refuses instead).",
            base.0.display(), b.name(), head.0.display(), h.name(), build(base.0, h), build(head.0, b)
        )),
        (b, h) => {
            let (tree, other) = if b.is_none() { (base.0, h) } else { (head.0, b) };
            let want = other.unwrap_or(Profile::Fast);
            Err(format!(
                "startup-pair: PROFILE UNKNOWN: {} has no build profile record (.profile, written last by `cargo xtask so`), \
                 so the pair could be across profiles. Rebuild it in the {} profile: {}.",
                tree.display(), want.name(), build(tree, want)
            ))
        }
    }
}

/// The commit of a base that is a source tree primed for the workload tools (`$HOME/wl/src/<40-hex sha>`,
/// validation/wl_prime_base.sh, built by wl_prep.sh); `None` for any other tree.
pub fn wl_source_sha(tree: &Path, home: &Path) -> Option<String> {
    let sha = tree.file_name()?.to_str()?;
    let hex = sha.len() == 40 && sha.bytes().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c));
    (hex && tree.parent()? == home.join("wl/src")).then(|| sha.to_string())
}

/// The base's static products in `want`'s profile, built (or taken from the cache) the way wl_prep.sh does:
/// validation/wl_lock.sh `wl_build_products` under the commit's lock, so it never races a workload job on that tree.
fn wl_products(root: &Path, sha: &str, want: Profile) -> Result<PathBuf, String> {
    let script = root.join("validation/wl_lock.sh");
    let out = Command::new("bash")
        .args(["-c", r#". "$1" && wl_lock "$2" && wl_build_products "$2" >&2 && echo "$HOME/wl/products/$(wl_key "$2")""#, "wl"])
        .arg(&script)
        .arg(sha)
        .env("WL_PROFILE", want.name())
        .env("WL_LINK", "static")
        .stderr(std::process::Stdio::inherit())
        .output()
        .map_err(|e| format!("bash {}: {e}", script.display()))?;
    let dir = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if !out.status.success() || dir.is_empty() {
        return Err(format!("startup-pair: building {sha}'s {} products with {} failed (see ~/wl/src/{sha}*.build.log)", want.name(), script.display()));
    }
    Ok(PathBuf::from(dir))
}

/// Links `tree`'s `bench/c/cbench_startup.c` against the products in `products` (`tree`'s `target/niji`, or a
/// wl_prep products directory) as `cargo xtask bench` does (`c_build`, `Build::Niji` in xtask bench), with a never-run
/// text pad of `pad` bytes right after the start object.
fn link(tree: &Path, products: &Path, pad: u64, exe: &Path) -> Result<(), String> {
    let dir = exe.parent().ok_or("no output directory")?;
    fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let cc = std::env::var("CC").unwrap_or_else(|_| "cc".into());
    let mut cmd = Command::new(cc);
    cmd.args(["-std=c17", "-O2", "-fno-builtin", "-static", "-nostdlib"]).arg(products.join("niji-crt1.o"));
    if pad > 0 {
        let s = dir.join(format!("textpad-{pad:#x}.s"));
        fs::write(&s, format!("\t.text\n\t.skip {pad}, 0xcc\n")).map_err(|e| format!("{}: {e}", s.display()))?;
        cmd.arg(&s);
    }
    cmd.arg("-I").arg(tree.join("include")).arg(tree.join(format!("bench/c/{BENCH}.c"))).arg(products.join("libc.a")).arg("-lgcc");
    let out = cmd.arg("-o").arg(exe).output().map_err(|e| format!("{BENCH}: {e}"))?;
    if !out.status.success() {
        return Err(format!("{BENCH} ({}) does not link:\n{}", tree.display(), String::from_utf8_lossy(&out.stderr)));
    }
    Ok(())
}

fn ro_count(exe: &Path) -> Result<usize, String> {
    let out = Command::new("readelf").arg("-lW").arg(exe).output().map_err(|e| format!("readelf: {e}"))?;
    read_only_loads(&String::from_utf8_lossy(&out.stdout)).map_err(|e| format!("{}: {e}", exe.display()))
}

/// The environment of one counted run of `cbench_startup` (D-X.228): its counted children exec at a fixed
/// address layout (`CBENCH_STARTUP_ASLR=0`, judged) or randomised (`=1`, reported only). Set either way, so an
/// inherited value never decides which.
pub fn counted_env(rows: &str, aslr: bool) -> [(&'static str, String); 3] {
    [("CBENCH_COUNTERS", "1".into()), ("CBENCH_ROWS", rows.to_string()), ("CBENCH_STARTUP_ASLR", if aslr { "1" } else { "0" }.into())]
}

/// `runs` interleaved rounds of both programs (the order alternates per round); `aslr`: children randomised.
fn measure(base: &Path, head: &Path, rows: &str, runs: usize, aslr: bool) -> Result<Pair, String> {
    let mut p = Pair::default();
    for r in 0..runs {
        let order = if r % 2 == 0 { [(base, 0), (head, 1)] } else { [(head, 1), (base, 0)] };
        for (exe, side) in order {
            let out = crate::bench::bench_output(crate::bench::c_command(BENCH, exe).envs(counted_env(rows, aslr))).map_err(|e| format!("{}: {e}", exe.display()))?;
            if !out.status.success() {
                return Err(format!("{} (counted run) failed: {}", exe.display(), String::from_utf8_lossy(&out.stderr).lines().filter(|l| !l.starts_with("ctr\t")).collect::<Vec<_>>().join("; ")));
            }
            for (row, v) in crate::bench::parse_counters(&out.stderr) {
                if v[0] <= 0.0 {
                    continue;
                }
                let e = p.rows.entry(row).or_insert_with(|| (Vec::new(), Vec::new(), v[4] < 0.0));
                if side == 0 { e.0.push(v[0]) } else { e.1.push(v[0]) }
            }
        }
    }
    if p.rows.is_empty() {
        return Err(format!("no counted row (CBENCH_COUNTERS=1 printed no `ctr` line for {rows}; perf_event_paranoid?)"));
    }
    Ok(p)
}

fn print_pair(label: &str, p: &Pair) {
    println!("{label}:");
    println!("| row | base min / median / max | head min / median / max | head - base (median) | verdict |");
    println!("|---|---|---|---|---|");
    for (row, (b, h, k)) in &p.rows {
        let (bm, bl, bh) = crate::bench::stats(b);
        let (hm, hl, hh) = crate::bench::stats(h);
        let v = if worse(b, h, *k) { "WORSE" } else { "ok" };
        println!("| {row}{} | {bl:.0} / {bm:.0} / {bh:.0} | {hl:.0} / {hm:.0} / {hh:.0} | {:+.0} | {v} |", if *k { " (user+kernel)" } else { "" }, hm - bm);
    }
    if let Some(s) = kernel_split(p) {
        println!("{s}");
    }
    println!(
        "(static programs only: a dynamic start, ld.so and libc.so.6, is not counted here; \
         count it with tools/snapshot/kit/execcount.c)"
    );
}

/// `startup_kinstr_c` split into its user part (`startup_instr_c`, the same program and environment) and its kernel
/// part (the difference), medians, so a user-mode move is not read as kernel slack. `None` without both rows.
pub fn kernel_split(p: &Pair) -> Option<String> {
    let (kb, kh, _) = p.rows.get("startup_kinstr_c")?;
    let (ub, uh, _) = p.rows.get("startup_instr_c")?;
    let med = |v: &[f64]| crate::bench::stats(v).0;
    let (ub, uh) = (med(ub), med(uh));
    let (kb, kh) = (med(kb) - ub, med(kh) - uh);
    let (du, dk, slack) = (uh - ub, kh - kb, KERNEL_SLACK * (kb + ub));
    Some(format!(
        "startup_kinstr_c split (medians): user base {ub:.0} head {uh:.0} ({du:+.0}, code); \
         kernel base {kb:.0} head {kh:.0} ({dk:+.0}, slack up to {slack:.0})"
    ))
}

/// How a wl_prep base's products are had in another profile: (commit, profile) -> products directory.
pub type BuildBase<'a> = &'a dyn Fn(&str, Profile) -> Result<PathBuf, String>;

/// The products directories the base and the head link, once both are known to come from one profile (else the
/// refusal of [`same_profile`]). A base that is a wl_prep source tree (`$HOME/wl/src/<sha>`) of another profile than
/// the head's takes its products in the head's profile from `build` (`None`: `--no-base-build`, refuse instead).
pub fn sides(base: &Path, head: &Path, home: &Path, build: Option<BuildBase>) -> Result<(PathBuf, PathBuf), String> {
    let has = |tree: &Path, dir: &Path| -> Result<(), String> {
        for f in ["libc.a", "niji-crt1.o"] {
            if !dir.join(f).exists() {
                return Err(format!("startup-pair: {} has no {f} (run `cargo xtask so` in {})", dir.display(), tree.display()));
            }
        }
        Ok(())
    };
    let head_products = head.join("target/niji");
    has(head, &head_products)?;
    let hp = crate::so::products_profile(&head_products);
    let mut base_products = base.join("target/niji");
    if let (Some(want), Some(build), Some(sha)) = (hp, build, wl_source_sha(base, home)) {
        let bp = crate::so::products_profile(&base_products);
        if bp != Some(want) {
            println!(
                "startup-pair: the base {} (wl_prep source) holds {} products, the head {}: taking {sha}'s {} products from validation/wl_lock.sh (built once, then cached)",
                base.display(),
                bp.map_or("unknown", Profile::name),
                want.name(),
                want.name()
            );
            base_products = build(&sha, want)?;
        }
    }
    has(base, &base_products)?;
    let base_named = if base_products == base.join("target/niji") { base.to_path_buf() } else { base_products.clone() };
    let p = same_profile((&base_named, crate::so::products_profile(&base_products)), (head, hp))?;
    println!("startup-pair: both sides built with the {} profile ({}, {})", p.name(), base_products.display(), head_products.display());
    Ok((base_products, head_products))
}

pub fn run(root: &Path, args: &[String]) -> Result<(), String> {
    let (mut base, mut head, mut runs, mut rows, mut head_pad) = (None::<PathBuf>, root.to_path_buf(), 5usize, ROWS.to_string(), 0u64);
    let mut no_base_build = false;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--base" => base = Some(PathBuf::from(it.next().ok_or("--base needs a libniji tree with its products built (`cargo xtask so`)")?)),
            "--head" => head = PathBuf::from(it.next().ok_or("--head needs a libniji tree")?),
            "--runs" => runs = it.next().and_then(|v| v.parse().ok()).filter(|&n| n > 0).ok_or("--runs needs a positive number")?,
            "--rows" => rows = it.next().filter(|v| !v.is_empty()).ok_or("--rows needs a comma list of cbench_startup rows")?.clone(),
            // Self-check: a fixed text pad on the head's program only (on top of the matching pad), the shape of a
            // change that does nothing but grow the text; with `--head` = `--base` the judged pair must be ok.
            "--head-pad" => head_pad = it.next().and_then(|v| v.parse().ok()).ok_or("--head-pad needs a byte count")?,
            // A wl_prep base of another profile than the head's is refused instead of built in the head's.
            "--no-base-build" => no_base_build = true,
            other => return Err(format!("startup-pair: unknown argument `{other}` (usage: cargo xtask startup-pair --base <tree> [--head <tree>] [--runs N] [--rows a,b] [--head-pad BYTES] [--no-base-build])")),
        }
    }
    let base = base.ok_or("startup-pair: --base <tree> is required (a libniji tree with its products built)")?;
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    let build = |sha: &str, p: Profile| wl_products(root, sha, p);
    let (base_products, head_products) = sides(&base, &head, &home, (!no_base_build).then_some(&build as BuildBase))?;
    let out = root.join("target/niji/bench/pair");
    let exe = |side: &str, pad: u64| out.join(format!("{side}-pad{pad:#x}")).join(BENCH);
    let mut counts = |pad: u64| -> Result<(usize, usize), String> {
        let (b, h) = (exe("base", pad), exe("head", pad));
        link(&base, &base_products, pad, &b)?;
        link(&head, &head_products, pad + head_pad, &h)?;
        Ok((ro_count(&b)?, ro_count(&h)?))
    };
    let (b0, h0) = counts(0)?;
    println!("startup-pair: read-only PT_LOADs after the text, unpadded: base {b0}, head {h0}");
    let pad = if b0 == h0 {
        None
    } else {
        let (pad, n) = matching_pad(&mut counts)?.ok_or(format!("startup-pair: LAYOUT-FLIP base {b0} head {h0}: no text pad up to {PAD_STEPS} pages gives both the same count"))?;
        println!("startup-pair: LAYOUT-FLIP base {b0} head {h0}: judged at text pad {pad:#x} (both {n})");
        Some(pad)
    };
    if head_pad > 0 {
        println!("startup-pair: self-check: the head's program carries {head_pad} more text bytes at every pad (--head-pad)");
    }
    let unpadded = measure(&exe("base", 0), &exe("head", 0), &rows, runs, false)?;
    print_pair(&format!("unpadded pair (base {b0}, head {h0} read-only PT_LOADs), fixed layout{}", if pad.is_some() { ", reported" } else { ", judged" }), &unpadded);
    let randomised = measure(&exe("base", 0), &exe("head", 0), &rows, runs, true)?;
    print_pair("unpadded pair, randomised layout (CBENCH_STARTUP_ASLR=1), reported, never judged (D-X.228)", &randomised);
    let padded = match pad {
        Some(p) => {
            let m = measure(&exe("base", p), &exe("head", p), &rows, runs, false)?;
            print_pair(&format!("padded pair (text pad {p:#x}), judged (ruling #7061)"), &m);
            Some(m)
        }
        None => None,
    };
    let bad = judged_worse(&unpadded, padded.as_ref());
    if bad.is_empty() {
        println!("startup-pair: ok ({runs} rounds per side)");
        Ok(())
    } else {
        Err(format!("startup-pair: WORSE on the judged pair: {}", bad.join(", ")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SPLIT: &str = "Program Headers:\n  Type Offset VirtAddr PhysAddr FileSiz MemSiz Flg Align\n  LOAD 0x000000 0x0000000000400000 0x0000000000400000 0x000270 0x000270 R   0x1000\n  LOAD 0x001000 0x0000000000401000 0x0000000000401000 0x05e2d1 0x05e2d1 R E 0x1000\n  LOAD 0x060000 0x0000000000460000 0x0000000000460000 0x00f000 0x00f000 R   0x1000\n  LOAD 0x070000 0x0000000000470000 0x0000000000470000 0x013000 0x013000 R   0x1000\n  LOAD 0x083e50 0x0000000000484e50 0x0000000000484e50 0x0031d8 0x00a2f8 RW  0x1000\n  TLS  0x083e50 0x0000000000484e50 0x0000000000484e50 0x000010 0x000058 R   0x8\n";

    // no spec clause (bench tooling, D-X.148): the read-only segments are counted after the text only, and a
    // non-LOAD header with the same flags (TLS) is not one.
    #[test]
    fn read_only_loads_counts_only_after_the_text() {
        assert_eq!(read_only_loads(SPLIT).unwrap(), 2);
        let one = SPLIT.replace("  LOAD 0x070000 0x0000000000470000 0x0000000000470000 0x013000 0x013000 R   0x1000\n", "");
        assert_eq!(read_only_loads(&one).unwrap(), 1);
        assert!(read_only_loads("  LOAD 0x0 0x0 0x0 0x10 0x10 R 0x1000\n").is_err());
    }

    // no spec clause (D-X.148, ruling #7061): the pad is the smallest one at which both counts agree, 0 when they
    // already do; none in range is reported, never a mismatched pad.
    #[test]
    fn matching_pad_is_the_smallest_pad_with_equal_counts() {
        // head splits until its text crosses the next boundary at 3 pages; base splits until 5.
        let at = |b_until: u64, h_until: u64| move |pad: u64| Ok((if pad < b_until * PAD_STEP { 1 } else { 2 }, if pad < h_until * PAD_STEP { 2 } else { 1 }));
        assert_eq!(matching_pad(at(3, 5)).unwrap(), Some((3 * PAD_STEP, 2)));
        let mut seen = Vec::new();
        let r = matching_pad(|pad| {
            seen.push(pad);
            Ok(if pad < 3 * PAD_STEP { (1, 2) } else { (2, 2) })
        })
        .unwrap();
        assert_eq!(r, Some((3 * PAD_STEP, 2)));
        assert_eq!(seen, vec![0, PAD_STEP, 2 * PAD_STEP, 3 * PAD_STEP]);
        assert_eq!(matching_pad(|_| Ok((1, 1))).unwrap(), Some((0, 1)));
        assert_eq!(matching_pad(|_| Ok((1, 2))).unwrap(), None);
    }

    fn pair(rows: &[(&str, &[f64], &[f64], bool)]) -> Pair {
        Pair { rows: rows.iter().map(|(r, b, h, k)| (r.to_string(), (b.to_vec(), h.to_vec(), *k))).collect() }
    }

    // no spec clause (D-X.148, ruling #7061): a change that only flips the read-only segment count passes (judged at
    // the matched pad), and a real cost at the matched pad still fails, user or kernel mode.
    #[test]
    fn a_flip_alone_passes_and_a_real_cost_at_the_matched_layout_fails() {
        let base_k = [165_900.0, 166_100.0, 166_400.0, 165_800.0, 166_000.0];
        let flip_k: Vec<f64> = base_k.iter().map(|v| v + 7_500.0).collect();
        let user = [2_151.0; 5];
        let unpadded = pair(&[("startup_kinstr_c", &base_k, &flip_k, true), ("startup_instr_c", &user, &user, false)]);
        assert_eq!(judged_worse(&unpadded, None), vec!["startup_kinstr_c".to_string()]);
        let matched = pair(&[("startup_kinstr_c", &base_k, &base_k, true), ("startup_instr_c", &user, &user, false)]);
        assert!(judged_worse(&unpadded, Some(&matched)).is_empty(), "a flip alone must pass at the matched pad");
        let cost_k: Vec<f64> = base_k.iter().map(|v| v + 3_000.0).collect();
        let cost = pair(&[("startup_kinstr_c", &base_k, &cost_k, true), ("startup_instr_c", &user, &[2_157.0; 5], false)]);
        assert_eq!(judged_worse(&unpadded, Some(&cost)), vec!["startup_instr_c".to_string(), "startup_kinstr_c".to_string()]);
        // kernel noise within the slack is not a cost; one user instruction above the base's maximum is.
        let noise: Vec<f64> = base_k.iter().map(|v| v + 1_000.0).collect();
        assert!(!worse(&base_k, &noise, true) && worse(&user, &[2_152.0; 5], false));
        // The split names the user and kernel parts of the kinstr row apart: here +6 user (code), +2994 kernel.
        let s = kernel_split(&cost).expect("both rows");
        assert!(s.contains("user base 2151 head 2157 (+6, code)") && s.contains("(+2994, slack"), "{s}");
        assert!(kernel_split(&pair(&[("startup_kinstr_c", &base_k, &base_k, true)])).is_none());
    }

    /// A tree with products of `profile` (`None`: no `.profile` marker) in `<dir>/<name>/target/niji`.
    fn tree(dir: &Path, name: &str, profile: Option<&str>) -> PathBuf {
        let t = dir.join(name);
        let n = t.join("target/niji");
        fs::create_dir_all(&n).unwrap();
        for f in ["libc.a", "niji-crt1.o"] {
            fs::write(n.join(f), "").unwrap();
        }
        if let Some(p) = profile {
            fs::write(n.join(".profile"), format!("{p}\n")).unwrap();
        }
        t
    }

    // no spec clause: tooling (STARTUP-PAIR-PROFILE-CHECK). A release base against a fast head is refused, naming
    // both profiles and the build of the matching one; two fast trees (and two release trees) pair.
    #[test]
    fn a_pair_across_profiles_is_refused_and_one_profile_pairs() {
        let dir = std::env::temp_dir().join(format!("niji-startpair-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let home = dir.join("home");
        let (rel, fast, fast2, rel2, none) = (tree(&dir, "rel", Some("release")), tree(&dir, "fast", Some("fast")), tree(&dir, "fast2", Some("fast")), tree(&dir, "rel2", Some("release")), tree(&dir, "none", None));
        let e = sides(&rel, &fast, &home, None).unwrap_err();
        assert!(e.contains("PROFILE MISMATCH") && e.contains("release profile") && e.contains("fast profile") && e.contains("NIJI_FULL_PROFILE=0 cargo xtask so"), "{e}");
        assert!(sides(&fast, &rel, &home, None).unwrap_err().contains("PROFILE MISMATCH"));
        assert_eq!(sides(&fast2, &fast, &home, None), Ok((fast2.join("target/niji"), fast.join("target/niji"))));
        assert!(sides(&rel2, &rel, &home, None).is_ok());
        // an unmarked side may be either profile: refused, on either side.
        assert!(sides(&none, &fast, &home, None).unwrap_err().contains("PROFILE UNKNOWN"));
        assert!(sides(&fast, &none, &home, None).unwrap_err().contains("PROFILE UNKNOWN"));
        // a non-wl base is never rebuilt, even with a builder: refused.
        let never = |_: &str, _: Profile| -> Result<PathBuf, String> { panic!("a base outside ~/wl/src is never built") };
        assert!(sides(&rel, &fast, &home, Some(&never)).unwrap_err().contains("PROFILE MISMATCH"));
        // a wl_prep base of the other profile takes the head's profile from the builder by default; refused without one.
        let sha = "e0eb6cee94f1cbf8c6baef1532e2649fce2d91b6";
        let wl = tree(&home.join("wl/src"), sha, Some("release"));
        let built = tree(&home.join("wl/products"), sha, Some("fast")).join("target/niji");
        let asked = std::cell::RefCell::new(Vec::new());
        let build = |s: &str, p: Profile| -> Result<PathBuf, String> {
            asked.borrow_mut().push((s.to_string(), p));
            Ok(built.clone())
        };
        assert_eq!(sides(&wl, &fast, &home, Some(&build)), Ok((built.clone(), fast.join("target/niji"))));
        assert_eq!(*asked.borrow(), vec![(sha.to_string(), Profile::Fast)]);
        assert!(sides(&wl, &fast, &home, None).unwrap_err().contains("PROFILE MISMATCH"));
        // a builder that hands back the wrong profile is still refused.
        let wrong = |_: &str, _: Profile| -> Result<PathBuf, String> { Ok(rel.join("target/niji")) };
        assert!(sides(&wl, &fast, &home, Some(&wrong)).unwrap_err().contains("PROFILE MISMATCH"));
        // a wl base already in the head's profile is used as it is.
        assert_eq!(sides(&wl, &rel, &home, Some(&never)), Ok((wl.join("target/niji"), rel.join("target/niji"))));
        let _ = fs::remove_dir_all(&dir);
    }

    // no spec clause: tooling (STARTUP-PAIR-DETERMINISTIC, D-X.228). The counted children of `cbench_startup` exec at
    // the layout their run asks for: randomisation off for the judged runs (whatever the parent's), on for the
    // reported ones (even under a parent with it off, `setarch -R`). The program is built against the host's C
    // library (the fork/exec path is the bench's own code); with CBENCH_STARTUP_CHILD naming the layout expected, each counted child
    // checks its own persona and the run fails on a mismatch, with or without a usable perf counter.
    #[test]
    fn counted_children_exec_at_the_layout_their_run_asks_for() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf();
        let dir = std::env::temp_dir().join(format!("niji-startpair-layout-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let exe = dir.join(BENCH);
        let cc = std::env::var("CC").unwrap_or_else(|_| "cc".into());
        let out = Command::new(&cc).args(["-std=c17", "-O2"]).arg(root.join(format!("bench/c/{BENCH}.c"))).arg("-o").arg(&exe).output().expect("cc");
        assert!(out.status.success(), "{cc} {BENCH}.c: {}", String::from_utf8_lossy(&out.stderr));
        let setarch = Command::new("setarch").arg("--help").output().is_ok_and(|o| o.status.success());
        if !setarch {
            eprintln!("counted_children_exec_at_the_layout_their_run_asks_for: setarch is not installed: the parent-fixed cases are not run");
        }
        for aslr in [false, true] {
            for parent_fixed in [false, true].into_iter().filter(|&f| !f || setarch) {
                let mut cmd = if parent_fixed {
                    let mut c = Command::new("setarch");
                    c.arg("-R").arg(&exe);
                    c
                } else {
                    Command::new(&exe)
                };
                let o = cmd.env_clear().env("PATH", "/usr/bin:/bin").envs(counted_env("startup_instr_c,startup_instr_setloc", aslr)).env("CBENCH_STARTUP_CHILD", if aslr { "random-layout" } else { "fixed-layout" }).output().unwrap();
                assert!(
                    o.status.success(),
                    "aslr {aslr}, parent fixed {parent_fixed}: {:?} {}",
                    o.status,
                    String::from_utf8_lossy(&o.stderr)
                );
            }
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_wl_source_tree_is_a_full_sha_under_home_wl_src() {
        let home = Path::new("/home/user");
        let sha = "e0eb6cee94f1cbf8c6baef1532e2649fce2d91b6";
        assert_eq!(wl_source_sha(&home.join("wl/src").join(sha), home).as_deref(), Some(sha));
        assert_eq!(wl_source_sha(&home.join("w/src").join(sha), home), None);
        assert_eq!(wl_source_sha(&home.join("wl/src/e0eb6cee9"), home), None);
        assert_eq!(wl_source_sha(&home.join("wl/src").join(sha.to_uppercase()), home), None);
        assert_eq!(wl_source_sha(Path::new("/elsewhere/wl/src").join(sha).as_path(), home), None);
    }
}
