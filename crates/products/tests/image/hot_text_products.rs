//! Page faults of short static programs (PAGEFAULTS-2): `tests/oracle/page_faults.c` linked
//! statically against the products reports its own fault count (`fault_count.h`). The
//! library's startup, stdio, printf and setlocale functions are grouped into `.text.hot.*`
//! (the build's traced `hot-text.list`, xtask/src/hottext.rs); scattered, the setlocale + printf
//! program touched ~34 separate 64 KiB text windows, one fault each. The bounds below hold the
//! grouped counts with headroom for layout-only deltas and fail when the grouping is lost; the
//! program runs without address-space randomisation, so a build gives the same count every run.
//! Faults are deterministic counters (WL gate rule), not timing.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing, missing_docs)]
#[path = "../../../core/tests/support/contain.rs"]
mod contain;
#[path = "../../../core/tests/support/fault_count.rs"]
mod fault_count;
#[path = "../../../core/tests/support/skip_note.rs"]
mod skip_note;
#[path = "../../../core/tests/support/scratch.rs"]
mod scratch;

use std::path::{Path, PathBuf};
use std::os::unix::fs::MetadataExt;
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

use niji_boundary::sys::CSys;
use niji_kernel::sys::Sys;
use niji_kernel::uapi::{ADDR_NO_RANDOMIZE, PERSONALITY_QUERY};

/// HOT-TEXT-BOUNDS-TABLE: every start-up bound of this file is a row of `tests/data/hot_text_bounds.tsv`, keyed by
/// the name the constant had (`TRUE_RATIO`, `FORK_BOUND`, `DYN_RATIO/true`, ...), its history in the `#` block above
/// it. One row per bound, sorted, never next to another row, so stories tightening different bounds merge cleanly
/// (as constants they sat on neighbouring lines and conflicted). [`parse_bounds`] holds the table to that layout.
const BOUNDS_TSV: &str = include_str!("../../../core/tests/data/hot_text_bounds.tsv");

/// One row of a bounds table: its key, its values, and whether it is an exact ratchet (a leading `=` on the value).
type BoundRow<'a> = (&'a str, Vec<u64>, bool);

/// A bounds table's rows, `(key, values, exact)`, in file order. A row is `key<TAB>value<TAB>what`, the value one
/// number or `fast/release`, led by `=` for an exact ratchet (ruling #9998: the bound is the measured count and may
/// only go down, so the tests print it `at its ratchet`, not as a near edge); a line starting with `#` is a comment,
/// an empty line separates. Refused: a row whose line before is not a comment of its own block, a row not followed
/// by an empty line (or the end), keys out of byte order or repeated, an empty `what`, a value that is not one or
/// two numbers.
fn parse_bounds(text: &str) -> Result<Vec<BoundRow<'_>>, String> {
    let mut rows: Vec<BoundRow<'_>> = Vec::new();
    let mut lines = text.lines().zip(1usize..).peekable();
    let mut above: Option<&str> = None;
    while let Some((line, n)) = lines.next() {
        let before = above.replace(line);
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if !before.is_some_and(|l| l.starts_with('#')) {
            return Err(format!("line {n}: a row without a `#` line of its own right above it (the rows must not touch)"));
        }
        if lines.peek().is_some_and(|(l, _)| !l.is_empty()) {
            return Err(format!("line {n}: a row not followed by an empty line (the rows must not touch)"));
        }
        let [key, value, what] = line.split('\t').collect::<Vec<_>>()[..] else {
            return Err(format!("line {n}: want three tab-separated columns (key, value, what): {line:?}"));
        };
        if key.is_empty() || key.trim() != key || what.trim().is_empty() {
            return Err(format!("line {n}: an empty or padded key, or no `what`: {line:?}"));
        }
        let (exact, value) = value.strip_prefix('=').map_or((false, value), |v| (true, v));
        let values = value.split('/').map(|v| v.parse::<u64>().map_err(|e| format!("line {n}: value {value:?}: {e}"))).collect::<Result<Vec<u64>, String>>()?;
        if values.len() > 2 {
            return Err(format!("line {n}: value {value:?}: one number or fast/release"));
        }
        if let Some((last, _, _)) = rows.last()
            && *last >= key {
                return Err(format!("line {n}: key {key:?} not after {last:?} (sorted by byte order, each key once)"));
            }
        rows.push((key, values, exact));
    }
    Ok(rows)
}

/// The rows of [`BOUNDS_TSV`], parsed once.
fn bounds_table() -> &'static [BoundRow<'static>] {
    static ROWS: std::sync::OnceLock<Vec<BoundRow<'static>>> = std::sync::OnceLock::new();
    ROWS.get_or_init(|| parse_bounds(BOUNDS_TSV).unwrap_or_else(|e| panic!("tests/data/hot_text_bounds.tsv: {e}")))
}

/// The values of row `key` of [`BOUNDS_TSV`].
fn bound_row(key: &str) -> &'static [u64] {
    bounds_table().iter().find(|(k, _, _)| *k == key).map(|(_, v, _)| v.as_slice()).unwrap_or_else(|| panic!("tests/data/hot_text_bounds.tsv has no row {key:?}"))
}

/// A per-profile bound (`fast/release`), indexed by [`profile_index`].
fn ratio_bounds(key: &str) -> [u64; 2] {
    match bound_row(key)[..] {
        [fast, release] => [fast, release],
        ref v => panic!("tests/data/hot_text_bounds.tsv row {key:?}: {v:?}, want fast/release"),
    }
}

/// A bound that does not depend on the profile (one number).
fn bound_value(key: &str) -> u64 {
    match bound_row(key)[..] {
        [v] => v,
        ref v => panic!("tests/data/hot_text_bounds.tsv row {key:?}: {v:?}, want one number"),
    }
}

/// Whether row `key` is an exact ratchet (`=` value): its count prints `at its ratchet`, not as a near edge.
fn bound_exact(key: &str) -> bool {
    bounds_table().iter().any(|(k, _, exact)| *k == key && *exact)
}

/// Print a count against row `key`'s bound: [`skip_note::ratchet`] for an exact row, else [`skip_note::bounded`].
fn report_bound(key: &str, what: &str, value: u64, bound: u64, detail: &str) {
    if bound_exact(key) {
        skip_note::ratchet(what, value, bound, detail);
    } else {
        skip_note::bounded(what, value, bound, detail);
    }
}

/// The keys the tests read; besides them the table holds only `DYN_START_RATIO/<CPU model>` rows (and must hold
/// `DYN_START_RATIO/*`).
const BOUND_KEYS: [&str; 20] = [
    "CLOCK_CALLS",
    "DYN_RATIO/locale",
    "DYN_RATIO/tool",
    "DYN_RATIO/true",
    "DYN_START_RATIO/*",
    "DYN_TRUE_BOUND",
    "EMPTY_CALLS",
    "FLOAT_RATIO",
    "FORK_BOUND",
    "FORK_MT_BOUND",
    "FORK_MT_PARENT_BOUND",
    "FORK_RATIO",
    "LOCALE_RATIO",
    "LOCALTIME_MKTIME_RATIO",
    "LOCALTIME_RATIO",
    "STATE_DECLARED_MAX",
    "THREE_CALLS",
    "TOOL_RATIO",
    "TRUE_BOUND",
    "TRUE_RATIO",
];

/// The `DYN_START_RATIO` bounds of a CPU model: its own row, else the `*` row.
fn dyn_start_bounds(model: &str) -> [u64; 2] {
    let own = format!("DYN_START_RATIO/{model}");
    ratio_bounds(if bounds_table().iter().any(|(k, _, _)| *k == own) { &own } else { "DYN_START_RATIO/*" })
}

/// HOT-TEXT-BOUNDS-TABLE; no spec clause (the test's own bounds). The table parses, holds a row for every key a test
/// reads with the value shape it reads (one number or fast/release), and no row nothing reads.
#[test]
fn harness_bounds_table_holds_exactly_the_bounds_the_tests_read() {
    let rows = bounds_table();
    let single = ["CLOCK_CALLS", "EMPTY_CALLS", "FORK_BOUND", "FORK_MT_BOUND", "FORK_MT_PARENT_BOUND", "STATE_DECLARED_MAX", "THREE_CALLS"];
    for key in BOUND_KEYS {
        let (_, v, _) = rows.iter().find(|(k, _, _)| *k == key).unwrap_or_else(|| panic!("no row {key:?}"));
        assert_eq!(v.len(), if single.contains(&key) { 1 } else { 2 }, "row {key:?}: {v:?}");
    }
    // Ruling #9998: the bounds set to the measured count (may only go down) are the exact rows; the ratios are
    // tolerance bounds whose near edge the gate warns.
    // STARTUP-FAULT-ROWS-EXACT (D-X.264): the absolute start-up rows, static and dynamic, are exact too.
    let exact = ["CLOCK_CALLS", "DYN_TRUE_BOUND", "EMPTY_CALLS", "FORK_BOUND", "FORK_MT_BOUND", "FORK_MT_PARENT_BOUND", "THREE_CALLS", "TRUE_BOUND"];
    for (key, v, is_exact) in rows {
        assert_eq!(*is_exact, exact.contains(key), "row {key:?}: exact (`=`) is for the ratchet rows {exact:?} only");
        let model = key.strip_prefix("DYN_START_RATIO/").is_some_and(|m| !m.is_empty());
        assert!(BOUND_KEYS.contains(key) || model, "row {key:?}: no test reads it");
        assert!(!model || v.len() == 2, "row {key:?}: {v:?}, want fast/release");
    }
}

/// HOT-TEXT-BOUNDS-TABLE; no spec clause. [`parse_bounds`] refuses every layout that would let two rows touch (and
/// so conflict in a merge of two stories each changing one), and the other malformed rows.
#[test]
fn harness_bounds_parser_refuses_touching_unsorted_and_malformed_rows() {
    let good = "# a\nA\t1\twhat a\n\n# b\nB\t2/3\twhat b\n\n# c\nC\t=4\twhat c\n";
    assert_eq!(parse_bounds(good), Ok(vec![("A", vec![1], false), ("B", vec![2, 3], false), ("C", vec![4], true)]));
    for (bad, why) in [
        ("# a\nA\t1\twhat a\nB\t2\twhat b\n", "not followed by an empty line"),
        ("# a\nA\t1\twhat a\n\nB\t2\twhat b\n", "without a `#` line"),
        ("A\t1\twhat a\n", "without a `#` line"),
        ("# a\nA\t1\twhat a\n# b\nB\t2\twhat b\n", "not followed by an empty line"),
        ("# b\nB\t1\twhat b\n\n# a\nA\t2\twhat a\n", "not after"),
        ("# a\nA\t1\twhat a\n\n# a\nA\t2\twhat a\n", "not after"),
        ("# a\nA\t1\n", "three tab-separated columns"),
        ("# a\nA\t1\t \n", "no `what`"),
        ("# a\nA \t1\twhat\n", "padded key"),
        ("# a\nA\tx\twhat\n", "value \"x\""),
        ("# a\nA\t==1\twhat\n", "value \"=1\""),
        ("# a\nA\t1/2/3\twhat\n", "one number or fast/release"),
    ] {
        let e = parse_bounds(bad).expect_err(bad);
        assert!(e.contains(why), "{bad:?}: {e}");
    }
}

/// The host classes `TRUE_RATIO` and the other ratio bounds were measured on (GATE-HONEST-METRICS, next
/// 0495c4684's fast products, warm-up + 5 runs, every run identical), libniji / reference, static probe: Skylake-SP
/// host (per-locale directories, no locale-archive) true 10 / 29, locale 56 / 53, tool 58 / 53, fork 5 / 7,
/// localtime and localtime + mktime 36 / 32, float 4 / 1; Haswell-EP and Zen 1 hosts (locale-archive) the same
/// but locale 43 / 39, tool 45 / 39. Dynamic probe: Skylake-SP true 65 / 49, locale 107 / 81, tool 109 / 81;
/// Haswell-EP and Zen 1 65 / 48, 93 / 66, 95 / 66. Each bound is the highest ratio, rounded up to a thousandth.
/// The release profile takes the same bounds until it is measured the same way (the absolute release counts
/// were at or under the fast ones: TRUE_BOUND 10 against 11, TOOL_BOUND 45 against 44).
const RATIO_HOSTS: &str = "Skylake-SP (per-locale directories), Haswell-EP and Zen 1 (locale-archive)";
const RUNS: usize = 5;
/// Every mode of `page_faults.c` whose first-call state is start-up state (the bounds below count each).
const STARTUP_PROBE_MODES: [&str; 10] = ["true", "locale", "tool", "fork", "mktime", "localtime", "localtime_mktime", "float", "strings", "rebind"];
/// The modes of `page_faults.c` whose state is not start-up state: they create a thread, whose caches and stacks
/// are first-use state outside the start-up bin (D-X.235). FORK_MT_BOUND and FORK_MT_PARENT_BOUND hold them.
const THREADED_PROBE_MODES: [&str; 2] = ["forkmt", "forkmt-parent"];

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// A generated start-up list (`hot-text.list`, `startup-data.keys`, ...) as the products were grouped from it: the
/// directory the products' `target/niji/.hot-lists` marker names (`target/product/<profile>`, written by the
/// build's own trace). No list is committed (LT-5, LAYOUT-DELETE-LISTS): products without the marker have none.
/// The build also writes its start-up data placement report there (`startup-state.tsv`).
fn generated_list(name: &str) -> PathBuf {
    let m = std::fs::read_to_string(root().join("target/niji/.hot-lists"))
        .unwrap_or_else(|e| panic!("target/niji/.hot-lists: {e}: no start-up lists (every product build writes them from a trace of itself: run `cargo xtask so`)"));
    hot_lists_dir(m.lines().next().expect("target/niji/.hot-lists: empty marker")).join(name)
}

/// The lists' directory as the marker's first line names it: relative to `target/niji` (BUILD-REPRODUCIBLE-PATHS:
/// the products name no tree path), or absolute in a marker an older build wrote.
fn hot_lists_dir(line: &str) -> PathBuf {
    let p = PathBuf::from(line);
    if p.is_relative() { root().join("target/niji").join(p) } else { p }
}

/// LAYOUT-TRACE-DEFAULT (rulings #5190-#5194): a product build traces its own start-up layout by default, so the
/// products under test carry the `target/niji/.hot-lists` marker, and every generated list it names is the one
/// the build grouped from (its FNV-1a hash as the marker records it) and holds keys (an ungrouped product's lists
/// are empty). Products of the ungrouped opt-out are not what ships. No spec clause (layout of the products).
#[test]
fn init_products_are_grouped_from_a_trace_of_their_own_build() {
    let r = root();
    assert!(r.join("target/niji/libc.a").exists(), "the products are missing: run `cargo xtask so`");
    let marker = std::fs::read_to_string(r.join("target/niji/.hot-lists")).unwrap_or_else(|e| {
        panic!("TRACE-AT-BUILD: target/niji/.hot-lists: {e}: the products carry no lists of their own trace; a product build traces its own layout (run `cargo xtask so`)")
    });
    let mut lines = marker.lines();
    let dir = hot_lists_dir(lines.next().expect("TRACE-AT-BUILD: empty marker"));
    let mut named = 0;
    for l in lines {
        let (name, want) = l.split_once(' ').unwrap_or_else(|| panic!("TRACE-AT-BUILD: marker line {l:?}"));
        let bytes = std::fs::read(dir.join(name)).unwrap_or_else(|e| panic!("TRACE-AT-BUILD: {}: {e}", dir.join(name).display()));
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for &b in &bytes {
            h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
        }
        assert_eq!(format!("{h:016x}"), want, "TRACE-AT-BUILD: {} changed after the build that grouped from it", dir.join(name).display());
        let keys = String::from_utf8_lossy(&bytes).lines().filter(|k| !k.trim().is_empty() && !k.starts_with('#')).count();
        if name == "hot-text.list" || name == "startup-text.keys" || name == "hot-text.signatures" {
            assert!(keys > 0, "TRACE-AT-BUILD: {} holds no key: an ungrouped product (NIJI_LAYOUT_TRACE=ungrouped)", dir.join(name).display());
        }
        named += 1;
    }
    // LAYOUT-WINDOW-BINS (D-X.103): hot-text.signatures is the fifth.
    assert_eq!(named, 5, "TRACE-AT-BUILD: the marker names {named} lists, want the 5 generated ones");
}

fn build(out: &Path) {
    build_with(out, &[]);
}

/// [`build`] with extra compiler driver arguments (e.g. `-Wl,-Map=<file>`).
fn build_with(out: &Path, extra: &[&str]) {
    build_crt1(out, extra, &root().join("target/niji/niji-crt1.o"));
}

/// [`build_with`] with another start file in place of `niji-crt1.o` (the pad links below).
fn build_crt1(out: &Path, extra: &[&str], crt1: &Path) {
    let r = root();
    let st = Command::new("cc")
        .args(["-std=gnu17", "-O1", "-static", "-nostdlib", "-fno-builtin"])
        .args(extra)
        .arg(crt1)
        .arg(r.join("crates/core/tests/oracle/page_faults.c"))
        .arg(r.join("target/niji/libc.a"))
        .arg("-lgcc")
        .arg("-o")
        .arg(out)
        .status()
        .expect("cc");
    assert!(st.success(), "page_faults.c does not link against the products");
}

/// HOTTEXT-VARIANCE: address-space randomisation (random stack offset, mmap base, vDSO) moves the
/// stack strings and the 64 KiB fault-around windows of the file mappings across page boundaries,
/// so one build read 18-20 / 63-66 / 66-68 (Skylake-SP host, 200 runs each). With `ADDR_NO_RANDOMIZE` the
/// same runs gave one value each. The persona is per thread and inherited at fork/spawn, so the
/// calling (test) thread sets it before it starts the program.
fn no_randomisation() {
    let cur = CSys.personality(PERSONALITY_QUERY).expect("personality query");
    CSys.personality(cur | ADDR_NO_RANDOMIZE).expect("personality ADDR_NO_RANDOMIZE");
    assert_eq!(CSys.personality(PERSONALITY_QUERY).ok(), Some(cur | ADDR_NO_RANDOMIZE), "ADDR_NO_RANDOMIZE did not stick");
}

/// HOTTEXT-ETXTBSY: copies `exe` to `run` so that `run` can be exec'd at once, even while other
/// threads of this process spawn programs. A copy written in this process (`std::fs::copy`) holds
/// a write fd on `run`; a child another test forks or spawns in that window inherits it (O_CLOEXEC
/// closes it only at that child's exec), so an exec of `run` right after the copy can fail with
/// ETXTBSY (seen once in STATIC-RELRO, #742). Here the write fd lives only in a `cp` process,
/// which has exited before this returns, so no process can still hold `run` open for writing.
fn stage(exe: &Path, run: &Path) {
    let st = Command::new("cp").arg("--").arg(exe).arg(run).stdin(Stdio::null()).status().expect("cp");
    assert!(st.success(), "cp {} {} failed: {st:?}", exe.display(), run.display());
}

/// The lowest fault count the program reports over [`RUNS`] runs of `mode` ([`fault_count::series`]), after one
/// discarded warm-up run. The counter includes what the child does between fork/spawn and exec;
/// the first spawn of a process touches spawn code its parent has not used yet (+1 once in every
/// 200-run series without randomisation), so it is not counted.
/// HOTTEXT-FAULT-ENV: the exec path, argv and environment strings sit at the top of the initial
/// stack, so their length decides (with the kernel's random sub-page offset) whether the stack
/// spans one more page; on Zen 1 host argv[0] or env of 2.5 KiB moved every count by +1. The program
/// therefore runs from a copy at a fixed-length private path, with a fixed argv[0], cwd and
/// environment, so the count does not depend on where the tree is checked out.
/// STARTUP-FAULTS-RESTORE-4: the program runs each mode as `relay <mode>`, in a vfork child of its
/// own (`page_faults.c`), so the counted process is spawned by the products' vfork + execve, not by
/// this test process. The gate runs this test twice, the second time with libniji's exports
/// interposed on the test process; spawned by the test, the counted process ran the test
/// process's spawn code before exec, and the whole-process modes (startup, setlocale + printf,
/// tool) read one more fault in that pass (CI, Skylake-SP host: 58 / 61 against bounds 57 / 60).
fn faults(exe: &Path, mode: &str) -> u64 {
    faults_env(exe, mode, &[])
}

/// The length of every [`call_dir`] path: the exec path (`<dir>/page_faults`) and so the start-up stack's
/// strings keep one length whatever the call (HOTTEXT-FAULT-ENV above). It is the length of the name the
/// bounds were measured with (`/tmp/nht-<pid:010>-<n>`, LOCALE-PER-DIR-LOAD), so the counts do not move.
const CALL_DIR_LEN: usize = "/tmp/nht-0000000000-0".len();

/// RELEASE-STEP-EXEC-FAIL: the private directory of one [`faults_env`] call, never another call's in this
/// process. Each call removes its directory at its start and its end. Under `cargo test` (the CI release step),
/// every test of this file runs in one process (one pid) on parallel threads, and the directory used to be
/// `<pid>-<call % 10>`: a call that ten later calls outlived had its staged program removed under it. (Measured
/// on the Skylake-SP host, release products, load up to 42: at most 5 later calls started during any call, so this
/// was a latent race, not shown to have fired.) nextest runs each test in a process of its own. The number is the
/// call's own count, at a fixed width, so the name keeps [`CALL_DIR_LEN`].
fn call_dir() -> PathBuf {
    static CALL: AtomicUsize = AtomicUsize::new(0);
    let n = CALL.fetch_add(1, Ordering::Relaxed);
    assert!(n < 10_000, "call_dir: {n} calls in one process; widen the number (and keep CALL_DIR_LEN)");
    PathBuf::from(format!("/tmp/n{:010}-{n:04}", std::process::id()))
}

/// no spec clause (the harness's `fault_count`). A run with a major fault is dropped, not counted, however low it
/// reads, and the series fails only when [`RUNS`] extra runs leave fewer than [`RUNS`] clean ones. The series pins
/// every file range its warm-up mapped, so a reference run stays exact when the page cache drops its files' pages
/// before every run (posix_fadvise DONTNEED, which drops the clean cached pages of a file nobody maps or locks).
#[test]
fn harness_fault_counts_pin_what_the_warm_up_mapped_and_drop_a_major_fault() {
    let line = "7f0000001000-7f0000003000 r-xp 00002000 fc:01 123                        /usr/lib/a b.so";
    let r = fault_count::parse(&format!("faults 53 major 0\n7ffd00000000-7ffd00001000 rw-p 00000000 00:00 0 [stack]\n{line}\n")).unwrap();
    let a = fault_count::Mapped { path: PathBuf::from("/usr/lib/a b.so"), dev: niji::fs::makedev(0xfc, 1), ino: 123, offset: 0x2000, len: 0x2000 };
    assert_eq!((r.count, r.major, &r.maps[..]), (53, 0, &[a.clone()][..]), "{line:?} was not read");
    assert_eq!(fault_count::parse("faults 52 major 3\n").map(|r| (r.count, r.major)), Ok((52, 3)), "the major faults were not read");
    for bad in ["faults -1 major 0", "faults 53 major -1", "faults 53", "major 0 faults 53", "faults 53 major", "minflt 53", "", "faults 53 major 0\n7f-7f r-xp"] {
        assert!(fault_count::parse(bad).is_err(), "{bad:?} was counted");
    }
    let report = |major, maps: Vec<fault_count::Mapped>| fault_count::Report { count: 53, major, maps };
    assert_eq!(fault_count::counted(&report(0, vec![a.clone()])), Some(53));
    assert_eq!(fault_count::counted(&report(1, vec![a])), None, "a run with a major fault was counted");
    // Scripted series (count, major faults), the warm-up first, mapping this test's own program.
    let me = std::env::current_exe().unwrap();
    let st = std::fs::metadata(&me).unwrap();
    let mapped = format!("00400000-00401000 r--p 00000000 {:x}:{:x} {} {}", niji::fs::major(st.dev()), niji::fs::minor(st.dev()), st.ino(), me.display());
    let scripted = |reports: &[(u64, u64)]| {
        let mut it = reports.iter();
        fault_count::series(RUNS, &[], |_| {}, |warm| {
            let (n, m) = it.next().expect("the series asked for more than RUNS extra runs");
            format!("faults {n} major {m}\n{}", if warm { mapped.as_str() } else { "" })
        })
    };
    let clean = [(53, 0); RUNS];
    let lower_major = [&[(50, 0), (52, 1)][..], &clean].concat();
    assert_eq!(scripted(&lower_major), Ok((50, clean.map(|r| r.0).to_vec())), "a run with a major fault or the warm-up was counted");
    let runs_extra = [&[(50, 0)][..], &[(40, 1); RUNS], &clean].concat();
    assert_eq!(scripted(&runs_extra).map(|s| s.1), Ok(clean.map(|r| r.0).to_vec()), "{RUNS} dropped runs failed the series");
    let one_more = [&[(50, 0)][..], &[(40, 1); RUNS + 1], &clean[1..]].concat();
    assert!(scripted(&one_more).is_err(), "fewer than {RUNS} clean runs of {} were counted", 2 * RUNS);
    // The build tree, not /tmp: the page cache of a RAM file system cannot be dropped this way.
    let dir = root().join(format!("target/niji-pin-{:010}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let pages = 64;
    let evict = |f: &Path| {
        let file = std::fs::File::open(f).unwrap();
        let fd = niji_kernel::Fd::new(std::os::fd::AsRawFd::as_raw_fd(&file));
        CSys.fadvise(fd, 0, 0, niji_kernel::uapi::POSIX_FADV_DONTNEED).expect("posix_fadvise");
    };
    let after_eviction = |f: &Path| -> usize {
        evict(f);
        let file = std::fs::File::open(f).unwrap();
        let fd = niji_kernel::Fd::new(std::os::fd::AsRawFd::as_raw_fd(&file));
        let r = CSys.mmap(0, pages * 4096, niji_kernel::uapi::PROT_READ, niji_kernel::uapi::MAP_SHARED, Some(fd), 0).expect("mmap");
        let mut v = vec![0u8; pages];
        CSys.mincore(&r, &mut v).expect("mincore");
        CSys.munmap(r).expect("munmap");
        v.iter().filter(|b| **b & 1 != 0).count()
    };
    let (free, pinned) = (dir.join("free"), dir.join("pinned"));
    for f in [&free, &pinned] {
        std::fs::write(f, vec![7u8; pages * 4096]).unwrap();
        std::fs::File::open(f).unwrap().sync_all().unwrap();
    }
    let resident = after_eviction(&free);
    if resident == pages {
        let _ = std::fs::remove_dir_all(&dir);
        skip_note::skipped("hot_text_products: posix_fadvise DONTNEED drops no page of the build tree's file system, so pinning is not shown");
        return;
    }
    let held = {
        let st = std::fs::metadata(&pinned).unwrap();
        let m = fault_count::Mapped { path: pinned.clone(), dev: st.dev(), ino: st.ino(), offset: 0, len: u64::try_from(pages * 4096).unwrap() };
        let other_fs = fault_count::Mapped { dev: st.dev() ^ 1, ..m.clone() };
        assert!(fault_count::pin(&[other_fs], &[]).is_err(), "a file of another file system with the mapped inode number was pinned");
        let _pin = fault_count::pin(&[m], &[]).unwrap();
        after_eviction(&pinned)
    };
    // A dynamic probe of the products whose program, ld.so and libc.so.6 the page cache dropped reports the major
    // faults that read them back.
    let lib = dir.join("dyn");
    let probe = dyn_startup_program(&lib);
    let objs = [probe.clone(), lib.join("ld-linux-x86-64.so.2"), lib.join("libc.so.6")];
    for f in &objs {
        std::fs::File::open(f).unwrap().sync_all().unwrap();
        after_eviction(f);
    }
    let o = Command::new(&probe).arg0("page_faults").arg("true").env_clear().env("LD_LIBRARY_PATH", &lib).current_dir("/").stdin(Stdio::null()).output().expect("the probe");
    let err = String::from_utf8_lossy(&o.stderr);
    let cold = fault_count::parse(&err);
    // The loader cache is mapped and unmapped before any report, so only its pin by name covers it (any program
    // start on the host reads it back, so evicting it shows nothing).
    let cache = Path::new("/etc/ld.so.cache");
    let cache_pinned = !cache.is_file() || fault_count::pin(&[], &[]).is_ok_and(|p| p.files.iter().any(|f| f == cache));
    // The dynamic reference, run from the build tree, with its program evicted before each counted run: pinned
    // from its warm-up's maps, it stays green. Only the build tree's file is evicted: the host's are shared.
    let series = reference_probe(true).map(|reference| {
        std::fs::File::open(&*reference).unwrap().sync_all().unwrap();
        let mut evicted = 0;
        let run = |warm: bool| {
            let o = Command::new(&*reference).arg("true").env_clear().envs(warm.then_some(("NIJI_MAPS", "1"))).current_dir("/").stdin(Stdio::null()).output().expect("the reference");
            assert!(o.status.success(), "{} true: {o:?}", reference.display());
            String::from_utf8_lossy(&o.stderr).into_owned()
        };
        let counts = fault_count::series(RUNS, &[], |_| {
            evict(&reference);
            evicted += 1;
        }, run);
        (counts, evicted)
    });
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(held, pages, "a pinned file lost pages to an eviction that left {resident} of {pages} pages of an unpinned one");
    assert!(cold.as_ref().is_ok_and(|r| r.major > 0), "a run with its program, ld.so and libc.so.6 evicted reported no major fault: {err:?}");
    assert!(cache_pinned, "a series does not pin the loader cache");
    match series {
        Some((counts, evicted)) => {
            let (_, seen) = counts.unwrap_or_else(|why| panic!("a reference series with its program evicted before each run: {why}"));
            assert!(evicted >= RUNS, "nothing was evicted");
            eprintln!("reference true, files evicted before each run: {seen:?}");
        }
        None => skip_note::skipped("hot_text_products: no dynamic reference probe, so a reference series is not shown"),
    }
}

#[test]
fn harness_fault_call_dirs_are_never_shared() {
    // RELEASE-STEP-EXEC-FAIL: no spec clause (this file's harness, `call_dir`). More calls than the
    // ten slots the directories used to rotate through: every call's directory differs, and all have
    // one length (the count must not move with which call it was).
    let dirs: Vec<PathBuf> = (0..32).map(|_| call_dir()).collect();
    for d in &dirs {
        assert_eq!(d.as_os_str().len(), CALL_DIR_LEN, "{} is not {CALL_DIR_LEN} bytes long", d.display());
    }
    let mut unique = dirs.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(unique.len(), dirs.len(), "two calls of call_dir share a directory: {dirs:?}");
}

/// RELEASE-STEP-EXEC-FAIL: `None` when the run `what` succeeded, else the failure with the run's stderr. Two
/// CI release steps read only an exit status (127, 99) from a counted run, which left the failing step unnamed.
/// STARTUP-RELAY-EXEC: the `page_faults` relay reports a failed exec as `errno <n>`; the failure adds
/// that errno's name (`errno 2 (No such file or directory ...)`).
fn run_failure(what: &str, o: &std::process::Output) -> Option<String> {
    (!o.status.success()).then(|| {
        let err = String::from_utf8_lossy(&o.stderr);
        let mut why = format!("{what} failed: {}; stderr: {:?}", o.status, err.trim());
        for n in err.split("errno ").skip(1).filter_map(|t| t.split(|c: char| !c.is_ascii_digit()).next()?.parse::<i32>().ok()) {
            why.push_str(&format!("; errno {n}: {}", std::io::Error::from_raw_os_error(n)));
        }
        why
    })
}

#[test]
fn harness_failed_run_reports_its_stderr() {
    // RELEASE-STEP-EXEC-FAIL: no spec clause (this file's harness, `run_failure`).
    let o = Command::new("sh").args(["-c", "echo 'page_faults: not found' >&2; exit 127"]).stdin(Stdio::null()).output().expect("sh");
    let why = run_failure("probe", &o).expect("a failed run must read as a failure");
    assert!(why.contains("127") && why.contains("page_faults: not found"), "the failure does not carry the status and stderr: {why}");
    let ok = Command::new("sh").args(["-c", "echo faults 1 major 0 >&2"]).stdin(Stdio::null()).output().expect("sh");
    assert_eq!(run_failure("probe", &ok), None);
    // STARTUP-RELAY-EXEC: the relay's `errno <n>` is named.
    let o = Command::new("sh").args(["-c", "echo 'page_faults relay: execve /x/page_faults failed: errno 2' >&2; exit 127"]).stdin(Stdio::null()).output().expect("sh");
    let why = run_failure("probe", &o).expect("a failed run must read as a failure");
    assert!(why.contains(&format!("errno 2: {}", std::io::Error::from_raw_os_error(2))), "the relay's errno is not named: {why}");
}

#[test]
fn harness_relay_names_a_failed_exec_and_its_errno() {
    // STARTUP-RELAY-EXEC: no spec clause (this file's harness, `page_faults.c` relay). The relay's
    // child execs the path the relay was exec'd by (AT_EXECFN). Exec'd as `/proc/self/fd/<n>` with <n>
    // close-on-exec, the relay itself starts (the kernel opens the path before it closes the descriptor),
    // and its child's exec of that path finds no descriptor <n>: the relay must name the path and the
    // errno (ENOENT), not exit 127 alone.
    use std::os::fd::AsRawFd;
    let r = root();
    assert!(r.join("target/niji/libc.a").exists(), "the products are missing: run `cargo xtask so`");
    if !Path::new("/proc/self/fd").is_dir() {
        eprintln!("SKIP harness_relay_names_a_failed_exec_and_its_errno: no /proc/self/fd (proc is not mounted)");
        return;
    }
    let exe = private_oracle("page_faults_relay_exec");
    build(&exe);
    let file = std::fs::File::open(&exe).unwrap(); // std opens it close-on-exec
    let via = format!("/proc/self/fd/{}", file.as_raw_fd());
    let o = Command::new(&via).arg0("page_faults").args(["relay", "true"]).current_dir("/").env_clear().stdin(Stdio::null()).output().expect("the relay");
    drop(file);
    let why = run_failure("relay true", &o).expect("the relay's exec of a closed descriptor's path succeeded");
    assert_eq!(o.status.code(), Some(127), "{why}");
    let named = format!("execve {via} failed: errno {}", 2);
    assert!(why.contains(&named) && why.contains(&std::io::Error::from_raw_os_error(2).to_string()), "the relay does not name its failed exec ({named}): {why}");
}

/// LOCALE-PER-DIR-LOAD (D-7.21): the locale data the probes count. Where `/usr/lib/locale` held a locale
/// archive, `LANG=en_US.UTF-8` mapped one file; a host with per-locale directories instead (a Skylake-SP
/// host after locales-all) maps about 13 (tool 58 and setlocale + printf 57 faults against 44 and 43, and the
/// tool count read 58 or 59 by text pad, failing `init_data_clusters_hold_at_every_text_phase`). The
/// probes therefore run with an archive of their own, holding only en_US.utf8 (host `localedef
/// --prefix`), bind-mounted on `/usr/lib/locale` in a user and mount namespace (`unshare -r -m`): the
/// counts then do not depend on the host's locale layout. Measured with one static probe: Skylake-SP host
/// (directories) 10 / 43 / 44 (start-up, setlocale + printf, tool) with this archive, the Zen 1
/// host 10 / 43 / 44 with its own archive and with this one. `Err` (no localedef, no user namespaces,
/// or a `sh` that adds environment strings) names why the host's own layout is counted instead.
fn probe_locale_archive() -> Result<&'static [u8], &'static str> {
    static ARCHIVE: std::sync::OnceLock<Result<Vec<u8>, String>> = std::sync::OnceLock::new();
    let built = ARCHIVE.get_or_init(|| {
        let r = make_probe_locale_archive();
        if let Err(why) = &r {
            eprintln!("NOTE: the page-fault probes count the host's own locale layout: {why}");
        }
        r
    });
    built.as_ref().map(Vec::as_slice).map_err(String::as_str)
}

fn make_probe_locale_archive() -> Result<Vec<u8>, String> {
    let root = std::env::temp_dir().join(format!("niji-hot-text-locale-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let dir = root.join("usr/lib/locale");
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let made = Command::new("localedef")
        .arg(format!("--prefix={}", root.display()))
        .args(["-i", "en_US", "-f", "UTF-8", "en_US.UTF-8"])
        .stdin(Stdio::null())
        .output();
    let archive = std::fs::read(dir.join("locale-archive"));
    // The namespace runs the same script as `faults_env`, with `env` in place of the probe.
    let ns = contain::user("unshare")
        .args(["-r", "-m", "sh", "-c", r#"mount --bind "$1" /usr/lib/locale || exit 99; unset PWD; exec env"#, "sh"])
        .arg(&dir)
        .current_dir("/")
        .env_clear()
        .env("LANG", "en_US.UTF-8")
        .stdin(Stdio::null())
        .output();
    let _ = std::fs::remove_dir_all(&root);
    let archive = match (made, archive) {
        (_, Ok(a)) if !a.is_empty() => a,
        (Ok(o), _) => return Err(format!("localedef wrote no archive: {}", String::from_utf8_lossy(&o.stderr).trim())),
        (Err(e), _) => return Err(format!("localedef cannot be run: {e}")),
    };
    match ns {
        Ok(o) if o.status.success() && o.stdout == b"LANG=en_US.UTF-8\n" => Ok(archive),
        Ok(o) if o.status.success() => Err(format!("sh adds to the environment: {:?}", String::from_utf8_lossy(&o.stdout))),
        Ok(o) => Err(format!("unshare -r -m with a bind mount failed ({}): {}", o.status, String::from_utf8_lossy(&o.stderr).trim())),
        Err(e) => Err(format!("unshare cannot be run: {e}")),
    }
}

/// [`faults`] with `env` added to the program's fixed environment (a dynamic program's `LD_LIBRARY_PATH`).
fn faults_env(exe: &Path, mode: &str, env: &[(&str, &str)]) -> u64 {
    // One directory per call (the tests run in parallel); the name always has the same length, and the
    // exec path `<dir>/page_faults` is as long as the earlier `/tmp/niji-hot-text-<pid>-<n>/p`.
    let dir = call_dir();
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let run = dir.join("page_faults");
    stage(exe, &run);
    // With the probe archive, `sh` (in the namespace) mounts it and execs the probe found through an
    // unexported PATH, so argv[0] is `page_faults` and the environment is LANG plus `env` only, as below.
    let locale = probe_locale_archive().ok().map(|a| {
        let l = dir.join("locale");
        std::fs::create_dir_all(&l).unwrap();
        scratch::write_system_file(&l.join("locale-archive"), a);
        l
    });
    no_randomisation();
    // The files the program maps stay in the page cache while it runs ([`fault_count::series`]); the archive,
    // bind-mounted in the namespace, is found by inode in `dir`.
    let counts = fault_count::series(RUNS, &[dir.as_path()], |_| {}, |warm| {
        let maps = warm.then_some(("NIJI_MAPS", "1"));
        let mut cmd = match &locale {
            Some(l) => {
                let mut c = contain::user("unshare");
                c.env_clear()
                    .env("LANG", "en_US.UTF-8")
                    .args(["-r", "-m", "sh", "-c"])
                    .arg(r#"mount --bind "$1" /usr/lib/locale || exit 99; unset PWD; PATH=$2; mode=$3; shift 3; for kv; do export "$kv"; done; exec page_faults relay "$mode""#)
                    .arg("sh")
                    .arg(l)
                    .arg(&dir)
                    .arg(mode)
                    .args(env.iter().chain(&maps).map(|(k, v)| format!("{k}={v}")));
                c
            }
            None => {
                let mut c = Command::new(&run);
                c.arg0("page_faults").arg("relay").arg(mode).env_clear().env("LANG", "en_US.UTF-8").envs(env.iter().chain(&maps).copied());
                c
            }
        };
        let first = cmd.get_program().to_owned();
        let o = cmd.current_dir("/").stdin(Stdio::null()).output().unwrap_or_else(|e| panic!("{} cannot be run: {e}", Path::new(&first).display()));
        // A failure of the namespace script (99: the bind mount; 127: `unshare`, `setpriv` or the probe could
        // not be executed; the relay's own exec of the counted run) names itself on stderr: the run's status
        // alone does not say which step failed.
        if let Some(why) = run_failure(&format!("{} {mode}", exe.display()), &o) {
            panic!("{why}");
        }
        String::from_utf8_lossy(&o.stderr).into_owned()
    });
    let _ = std::fs::remove_dir_all(&dir);
    let (warm, seen) = counts.unwrap_or_else(|why| panic!("{} {mode}: {why}", exe.display()));
    eprintln!("faults {mode}: warm-up {warm}, runs {seen:?}");
    seen.into_iter().min().unwrap()
}

#[test]
fn init_short_programs_stay_within_their_page_fault_bounds() {
    // PAGEFAULTS-2: hot-text grouping of the startup, setlocale and printf paths.
    let r = root();
    assert!(r.join("target/niji/libc.a").exists(), "the products are missing: run `cargo xtask so`");
    // The locale comes from an archive, as the workloads the WL gate counts had it when the bounds were
    // measured: the probes' own (`probe_locale_archive`), or the host's where that cannot be made.
    let all = Command::new("locale").arg("-a").output().expect("locale -a");
    assert!(String::from_utf8_lossy(&all.stdout).lines().any(|l| l == "en_US.utf8"), "en_US.UTF-8 is not installed (locale-gen en_US.UTF-8)");
    let exe = private_oracle("page_faults_niji");
    build(&exe);
    let (t, l) = (faults(&exe, "true"), faults(&exe, "locale"));
    // Before the reference: it holds on a host with no static C library of its own too.
    check_exact("TRUE_BOUND", "startup-only program", t, "start-up wrote, read or ran a page more?");
    let Some(reference) = reference_probe(false) else { return };
    check_ratio("startup-only program", t, faults(&reference, "true"), ratio_bounds("TRUE_RATIO"), "start-up grew or its text left the hot group?");
    check_ratio("setlocale + printf program", l, faults(&reference, "locale"), ratio_bounds("LOCALE_RATIO"), "hot-text grouping lost?");
}

/// GATE-HONEST-METRICS (#8135): `page_faults.c` linked against the host's C library (the reference), static
/// or as a position-independent dynamic program, with the host's compiler, in `target/test-oracles`; run with
/// [`faults`] like the products' probe, on the same host, it is the denominator of every fault ratio. `None`,
/// with the reason printed, where the host's C library has no static archive.
fn reference_probe(dynamic: bool) -> Option<PrivateOracle> {
    let exe = private_oracle(if dynamic { "page_faults_reference_dyn" } else { "page_faults_reference" });
    let link: &[&str] = if dynamic { &["-fPIE", "-pie"] } else { &["-static"] };
    let o = Command::new("cc")
        .args(["-std=gnu17", "-O1", "-fno-builtin"])
        .args(link)
        .arg(root().join("crates/core/tests/oracle/page_faults.c"))
        .arg("-o")
        .arg(&*exe)
        .stdin(Stdio::null())
        .output()
        .expect("cc");
    if !o.status.success() {
        eprintln!("SKIP: page_faults.c does not link against the host's C library ({}): {}", if dynamic { "dynamic" } else { "static" }, String::from_utf8_lossy(&o.stderr).trim());
        return None;
    }
    Some(exe)
}

/// HOTTEXT-REFERENCE-COPY-RACE: a program this file links into `target/test-oracles`, under a name no other
/// call uses (`<name>.<pid>.<n>`), removed when dropped. [`stage`] copies the program with `cp`, which refuses a
/// source whose name was replaced while it copied; a shared name (`page_faults_reference`, which every call relinked
/// and renamed into place) was replaced under another test's copy (canary train 1122, `cp: skipping file ...
/// as it was replaced while being copied`). Written directly by `cc -o`, a shared name could also be copied half
/// written by a concurrent run of the same test. Every call already linked its own program, so a private name
/// costs no extra link. The number tells apart the threads of one process (`cargo test`).
fn private_oracle(name: &str) -> PrivateOracle {
    static SEQ: AtomicUsize = AtomicUsize::new(0);
    let dir = root().join("target/test-oracles");
    std::fs::create_dir_all(&dir).unwrap();
    let n = SEQ.fetch_add(1, Ordering::Relaxed);
    PrivateOracle(dir.join(format!("{name}.{}.{n}", std::process::id())))
}

/// The path of a [`private_oracle`]; the file is removed when this is dropped (a failing test unwinds through it).
struct PrivateOracle(PathBuf);

impl std::ops::Deref for PrivateOracle {
    type Target = Path;
    fn deref(&self) -> &Path {
        &self.0
    }
}

#[test]
fn harness_private_oracles_are_never_shared_and_go_when_dropped() {
    // HOTTEXT-REFERENCE-COPY-RACE: no spec clause (this file's harness, `private_oracle`). Two calls for one
    // program never get one path (a shared one could be replaced or half written under another test's `cp`),
    // and each file is gone once its guard is dropped, so the per-call names do not pile up in the target.
    let made: Vec<PrivateOracle> = (0..32).map(|_| private_oracle("page_faults_reference")).collect();
    let mut paths: Vec<PathBuf> = made.iter().map(|o| o.to_path_buf()).collect();
    paths.sort();
    paths.dedup();
    assert_eq!(paths.len(), made.len(), "two calls of private_oracle share a path: {paths:?}");
    for o in &made {
        std::fs::write(&**o, b"probe").unwrap();
    }
    drop(made);
    let left: Vec<&PathBuf> = paths.iter().filter(|p| p.exists()).collect();
    assert!(left.is_empty(), "dropped private oracles were not removed: {left:?}");
}

impl AsRef<Path> for PrivateOracle {
    fn as_ref(&self) -> &Path {
        &self.0
    }
}

impl Drop for PrivateOracle {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// GATE-HONEST-METRICS (#8135, D-X.165): `niji` page faults of a probe mode against `reference`, the same
/// mode of [`reference_probe`] on this host. Fails (through [`fault_bound`]: a report unless enforced) when the
/// ratio exceeds `bounds[profile]` thousandths; the absolute counts are printed and do not gate.
fn check_ratio(what: &str, niji: u64, reference: u64, bounds: [u64; 2], hint: &str) {
    let p = profile_index();
    let (bound, profile) = (bounds[p], ["fast", "release"][p]);
    let reference = reference.max(1);
    let ratio = niji.saturating_mul(1000).div_ceil(reference);
    skip_note::bounded(&format!("{what}, {profile}"), ratio, bound, &format!("page-fault ratio in 1/1000: {niji} page faults, the reference {reference}; measured on {RATIO_HOSTS}"));
    fault_bound(
        niji.saturating_mul(1000) <= bound.saturating_mul(reference),
        &format!("{what} ({profile} products): {niji} page faults against the reference's {reference} on this host, ratio {ratio}/1000 > {bound}/1000 ({hint})"),
    );
}

/// STARTUP-FAULT-ROWS-EXACT (D-X.264): `count` page faults against the exact row `key` (`=fast/release`), printed
/// `at its ratchet` (or how far under it). Blocking on every host and whatever [`FAULT_BOUNDS_ENV`] says, unlike the
/// ratios: the counts are exact ([`fault_count::series`]), so one fault more is a change of the products.
fn check_exact(key: &str, what: &str, count: u64, hint: &str) {
    let p = profile_index();
    let (bound, profile) = (ratio_bounds(key)[p], ["fast", "release"][p]);
    report_bound(key, &format!("{what}, {profile}"), count, bound, "page faults, absolute, exact (D-X.264)");
    if let Some(why) = exact_failure(key, &format!("{what} ({profile} products)"), count, bound, hint) {
        panic!("{why}");
    }
}

/// [`check_exact`]'s verdict: the failure message when `count` is over `bound`, else `None`.
fn exact_failure(key: &str, what: &str, count: u64, bound: u64, hint: &str) -> Option<String> {
    (count > bound).then(|| format!("{what}: {count} page faults > {key} {bound}, its exact row in tests/data/hot_text_bounds.tsv ({hint})"))
}

/// STARTUP-FAULT-ROWS-EXACT (D-X.264); no spec clause (the test's own bounds). An exact start-up row refuses one
/// fault over its bound and passes at it and under it, and the verdict does not read [`FAULT_BOUNDS_ENV`] (it
/// blocks where the ratios only report).
#[test]
fn harness_exact_startup_rows_refuse_one_fault_more_whatever_the_bounds_switch() {
    for key in ["TRUE_BOUND", "DYN_TRUE_BOUND"] {
        assert!(bound_exact(key), "{key} is not an exact (`=`) row");
        for bound in ratio_bounds(key) {
            assert_eq!(exact_failure(key, "probe", bound, bound, "h"), None, "{key} at its bound {bound}");
            assert_eq!(exact_failure(key, "probe", bound.saturating_sub(1), bound, "h"), None, "{key} under its bound {bound}");
            let e = exact_failure(key, "probe", bound + 1, bound, "h").unwrap_or_else(|| panic!("{key}: one fault over {bound} passed"));
            assert!(e.contains(key) && e.contains(&format!("{} page faults > {key} {bound}", bound + 1)), "{e}");
        }
    }
    let src = include_str!("hot_text_products.rs");
    let body = src.split("fn exact_failure(").nth(1).and_then(|b| b.split("\n}\n").next()).expect("exact_failure's body");
    assert!(!body.contains("FAULT_BOUNDS_ENV") && !body.contains("fault_bound("), "exact_failure reads the report-only switch");
    let check = src.split("fn check_exact(").nth(1).and_then(|b| b.split("\n}\n").next()).expect("check_exact's body");
    assert!(check.contains("panic!") && !check.contains("fault_bound("), "check_exact does not block");
}

/// The installation prefix of the coexist package flavour (tools/deb/build.sh): its interpreter opens its
/// configuration files below it, not below `/`.
const COEXIST_PREFIX: &str = "/usr/lib/niji";

/// LDSO-TRACE-SCRATCH-RACE: the lock `cargo xtask ldso-trace` holds for its whole run (`LDSO_TRACE_LOCK` of
/// xtask/src/so/ld.rs; the same path).
const LDSO_TRACE_LOCK: &str = "target/product/ld-prefix/.lock";

/// LDSO-TRACE-PREFIX; no spec clause (the product build's interpreter trace). A product build traces its
/// interpreter with the build's installation prefix: `cargo xtask ldso-trace` compiles the interpreter again
/// with the coexist prefix and runs `tools/hottext/ldso_trace.sh` on it. The trace must read no host file
/// (trace_gdb.py fails it on a configuration file below the prefix that the trace does not redirect) and must
/// give the same names as the products' own trace (the hot list is the same function of the tree in both
/// flavours).
///
/// LDSO-TRACE-SCRATCH-RACE; no spec clause (the tooling's own contract). Two runs at once on one tree both pass:
/// the command holds the tree's [`LDSO_TRACE_LOCK`] for its whole run (its cargo build output and scratch
/// directory are fixed paths; two runs once wiped each other's files, #141). Deterministic: this test holds the
/// lock while it starts both runs, and each must say it waits for it before it ends (a run that takes no lock
/// ends first, whatever the timing), then both must succeed once the lock is released.
#[test]
fn init_prefixed_interpreter_trace_reads_no_host_file_and_matches_the_products_trace() {
    use std::io::{BufRead, BufReader, Read};
    let r = root();
    assert!(r.join("target/niji/ld-linux-x86-64.so.2").exists(), "the products are missing: run `cargo xtask so`");
    assert!(r.join("tools/hottext/ldso_trace.sh").exists());
    let path = r.join(LDSO_TRACE_LOCK);
    std::fs::create_dir_all(path.parent().expect("the lock's directory")).expect("the lock's directory");
    let lock = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(&path).expect("the ldso-trace lock");
    lock.lock().expect("flock of the ldso-trace lock");
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let (tx, rx) = std::sync::mpsc::channel::<(usize, Option<String>)>();
    let mut runs: Vec<_> = (0..2)
        .map(|i| {
            let mut c = Command::new(&cargo)
                .current_dir(&r)
                .args(["xtask", "ldso-trace", "--prefix", COEXIST_PREFIX])
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .expect("cargo xtask ldso-trace");
            let mut stdout = c.stdout.take().expect("stdout");
            let out = std::thread::spawn(move || {
                let mut s = String::new();
                let _ = stdout.read_to_string(&mut s);
                s
            });
            let (stderr, tx) = (c.stderr.take().expect("stderr"), tx.clone());
            let err = std::thread::spawn(move || {
                let mut all = Vec::new();
                for l in BufReader::new(stderr).lines().map_while(Result::ok) {
                    let _ = tx.send((i, Some(l.clone())));
                    all.push(l);
                }
                let _ = tx.send((i, None));
                all
            });
            (c, out, err)
        })
        .collect();
    drop(tx);
    let mut waiting = [false; 2];
    while waiting != [true; 2] {
        let (i, line) = rx.recv().expect("a line or the end of a run's stderr");
        match line {
            Some(l) => waiting[i] |= l.contains("ldso-trace: another run in this tree holds") && l.contains("waiting for it to finish"),
            None if !waiting[i] => {
                for (c, _, _) in &mut runs {
                    let _ = c.kill();
                    let _ = c.wait();
                }
                panic!("run {i} of `cargo xtask ldso-trace` ended without waiting for {} held by this test: two runs at once share its build output and scratch", path.display());
            }
            None => {}
        }
    }
    drop(lock);
    for (i, (mut c, out, err)) in runs.into_iter().enumerate() {
        let st = c.wait().expect("wait for cargo xtask ldso-trace");
        let (out, err) = (out.join().expect("stdout reader"), err.join().expect("stderr reader"));
        let tail = &err[err.len().saturating_sub(12)..];
        assert!(st.success(), "prefixed interpreter trace (run {i} of two at once) failed ({st}):\n{out}\n{}", tail.join("\n"));
        assert_eq!(out.matches("the same as the products' own trace").count(), 2, "run {i}: {out}");
    }
}

/// LAYOUT-LDSO-ORDER; no spec clause (layout of the products). `page_faults.c` linked as a dynamic program of the
/// products: the whole process's faults per mode against the reference's dynamic probe, bounded by the `DYN_RATIO/<mode>`
/// rows of tests/data/hot_text_bounds.tsv (their blocks hold the history).
#[test]
fn init_dynamic_startup_only_program_stays_within_its_page_fault_bound() {
    let lib = PathBuf::from(format!("/tmp/niji-hot-ldso-{:010}", std::process::id()));
    let modes = dyn_probe_modes();
    let t = dyn_startup_faults(&lib, &modes);
    let start = modes.iter().position(|m| *m == "true").expect("tools/hottext/dyn_rows.txt holds true");
    check_exact("DYN_TRUE_BOUND", "dynamic program, mode true", t[start], "start-up or the interpreter wrote, read or ran a page more?");
    let Some(reference) = reference_probe(true) else { return };
    for (mode, n) in modes.iter().zip(t) {
        let bounds = ratio_bounds(&format!("DYN_RATIO/{mode}"));
        let what = format!("dynamic program, mode {mode}");
        check_ratio(&what, n, faults(&reference, mode), bounds, "the interpreter's start-up text left its group (ldso-text.list), or start-up grew?");
    }
}

/// GATE-HONEST-METRICS (#8136): the dynamic probe's modes, how users run libniji (D-X.141): start-up only,
/// then the setlocale + printf and the coreutils-shaped programs, whose faults are the largest gap to the
/// reference users pay (+27 to +29, TEST-BOUNDS-AUDIT). Each against the same mode of the reference's dynamic
/// probe on the same host ([`check_ratio`]). The modes are the rows of `tools/hottext/dyn_rows.txt`, which
/// `tools/hottext/ldso_trace.sh` reads too: it traces each row or the row names why not (D-X.1005).
fn dyn_probe_modes() -> Vec<&'static str> {
    include_str!("../../../../tools/hottext/dyn_rows.txt")
        .lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
        .filter_map(|l| l.split_whitespace().next())
        .collect()
}

/// DYN-START-SPEED-2; no spec clause (cost of the products). The start-up count of the program above does
/// not depend on the file system that holds ld.so and libc.so.6: the same products staged on the RAM file
/// system (/dev/shm, tmpfs) and under the build tree (another file system on the build hosts) read the same
/// count. The loader places each whole-file view it reads an object through at a 64 KiB-aligned address
/// (`map_view`), so the view's fault-around windows follow the file offsets; a view left where the kernel
/// puts a file mapping (2 MiB-aligned on a file system with large folios, page-aligned on tmpfs) read one
/// more fault on tmpfs than on ext4 (Skylake-SP host, release: 68 / 67). Both directory names have the same
/// length, so the strings on the program's stack and in the loader's tables are the same size. Skipped, with
/// the reason printed, when the two directories are on the same kind of file system.
#[test]
fn init_dynamic_startup_fault_count_does_not_depend_on_the_file_system() {
    let r = root();
    let pid = std::process::id();
    let a = r.join(format!("target/niji-fs-{pid:010}"));
    let pad = a.as_os_str().len().saturating_sub(format!("/dev/shm/niji-fs-{pid:010}").len());
    let b = PathBuf::from(format!("/dev/shm/niji-fs-{}{pid:010}", "x".repeat(pad)));
    if !Path::new("/dev/shm").is_dir() {
        eprintln!("SKIP: no /dev/shm on this host, no second file system to compare with");
        return;
    }
    let kind = |d: &Path| {
        std::fs::create_dir_all(d).unwrap();
        let o = Command::new("stat").args(["-f", "-c", "%T"]).arg(d).output().expect("stat -f");
        String::from_utf8_lossy(&o.stdout).trim().to_string()
    };
    let (ka, kb) = (kind(&a), kind(&b));
    if ka == kb {
        let _ = std::fs::remove_dir_all(&a);
        let _ = std::fs::remove_dir_all(&b);
        eprintln!("SKIP: the build tree and /dev/shm are both on {ka}: no second file system to compare with");
        return;
    }
    assert_eq!(a.as_os_str().len(), b.as_os_str().len(), "{} and {} differ in length", a.display(), b.display());
    let (ta, tb) = (dyn_startup_faults(&a, &["true"])[0], dyn_startup_faults(&b, &["true"])[0]);
    eprintln!("dynamic startup-only program: {ta} page faults with the objects on {ka}, {tb} on {kb}");
    assert_eq!(ta, tb, "the start-up fault count depends on the file system holding ld.so and libc.so.6 ({ka}: {ta}, {kb}: {tb}): a whole-file view left where the kernel places it?");
}

/// Stage ld.so and libc.so.6 of the products in the new directory `lib` (removed afterwards), link
/// `oracle/page_faults.c` as a position-independent program whose interpreter and LD_LIBRARY_PATH are
/// that directory, and return its whole-process faults in each of `modes` ([`faults_env`]).
fn dyn_startup_faults(lib: &Path, modes: &[&str]) -> Vec<u64> {
    let exe = dyn_startup_program(lib);
    let path = lib.display().to_string();
    let t = modes.iter().map(|m| faults_env(&exe, m, &[("LD_LIBRARY_PATH", path.as_str())])).collect();
    let _ = std::fs::remove_dir_all(lib);
    t
}

/// Stages ld.so and libc.so.6 of the products in the new directory `lib` and links `oracle/page_faults.c` there
/// as a position-independent program whose interpreter is that directory's ld.so; returns the program.
fn dyn_startup_program(lib: &Path) -> PathBuf {
    let r = root();
    let p = r.join("target/niji");
    assert!(p.join("ld-linux-x86-64.so.2").exists(), "the products are missing: run `cargo xtask so`");
    let lib = lib.to_path_buf();
    let _ = std::fs::remove_dir_all(&lib);
    std::fs::create_dir_all(&lib).unwrap();
    for f in ["ld-linux-x86-64.so.2", "libc.so.6"] {
        stage(&p.join(f), &lib.join(f));
    }
    let exe = lib.join("page_faults_dyn");
    dyn_link(&lib, &r.join("crates/core/tests/oracle/page_faults.c"), &exe);
    exe
}

/// GATE-HONEST-METRICS (#8144): the run-to-run spread of the kernel's instructions for the dynamic empty main, 20
/// runs, three series per host, measured before deciding whether to gate them: Skylake-SP host, libniji min 759,876
/// to max 841,719 (max - min up to 10.6% of the median), the reference 578,365 to 655,440 (up to 12%); medians of
/// the three series within 0.8%. Over 1%: reported, not gated (the owner's rule for #8144).
/// Haswell-EP: libniji 748,348 to 825,081 (up to 10.2%), the reference 564,651 to 653,838 (up to 15.5%); Zen 1:
/// libniji 769,648 to 890,224 (up to 15.4%), the reference 582,292 to 702,423 (up to 20%). The minimum of 20 is
/// steadier (within 0.4% across series for libniji, 1.1% for the reference); median ratio libniji / reference
/// 1.30 to 1.32 on the three classes.
const DYN_KERNEL_SPREAD: &str = "run-to-run spread of 20 runs up to 10.6% (Skylake-SP), 10.2% (Haswell-EP), 15.4% (Zen 1): over 1%";

/// Runs of [`init_dynamic_empty_main_stays_within_its_instruction_bound`] per program.
const DYN_INSTR_RUNS: &str = "21";

/// The products' staging directory for a dynamic program: the interpreter and libc.so.6 copied to a
/// fixed-length private path, which the program's `PT_INTERP` names and `LD_LIBRARY_PATH` points to.
fn dyn_stage(tag: &str) -> PathBuf {
    let p = root().join("target/niji");
    assert!(p.join("ld-linux-x86-64.so.2").exists(), "the products are missing: run `cargo xtask so`");
    let lib = PathBuf::from(format!("/tmp/niji-{tag}-{:010}", std::process::id()));
    let _ = std::fs::remove_dir_all(&lib);
    std::fs::create_dir_all(&lib).unwrap();
    for f in ["ld-linux-x86-64.so.2", "libc.so.6"] {
        stage(&p.join(f), &lib.join(f));
    }
    lib
}

/// Links `src` as a position-independent program of the products staged in `lib` ([`dyn_stage`]).
fn dyn_link(lib: &Path, src: &Path, exe: &Path) {
    dyn_link_with(lib, src, exe, &[]);
}

/// [`dyn_link`] with the shared objects `objs` linked in after `src` (each a `DT_NEEDED` of the program).
/// The link is `tools/hottext/dyn_link.sh`, the one `tools/hottext/ldso_trace.sh` links its traced program with
/// (D-X.1005): the trace runs the program these tests count.
fn dyn_link_with(lib: &Path, src: &Path, exe: &Path, objs: &[PathBuf]) {
    let r = root();
    let st = Command::new("sh")
        .arg(r.join("tools/hottext/dyn_link.sh"))
        .arg(r.join("target/niji"))
        .arg(lib.join("ld-linux-x86-64.so.2"))
        .arg(lib.join("libc.so.6"))
        .arg(exe)
        .arg(src)
        .args(objs)
        .status()
        .expect("sh tools/hottext/dyn_link.sh");
    assert!(st.success(), "{} does not link as a dynamic program of the products", src.display());
}

/// The median user-mode instructions of `exe` from exec to exit (`oracle/exec_instr.c`, built with the
/// host's compiler), run with only `env`; `None` when this host gives no instruction counter (the
/// harness's message is printed).
fn exec_instr(lib: &Path, exe: &Path, env: &[(&str, &str)]) -> Option<(u64, Option<[u64; 3]>)> {
    let counter = lib.join("exec_instr");
    if !counter.exists() {
        let st = Command::new("cc").args(["-O1", "-o"]).arg(&counter).arg(root().join("crates/core/tests/oracle/exec_instr.c")).status().expect("cc");
        assert!(st.success(), "oracle/exec_instr.c does not build");
    }
    no_randomisation();
    let mut cmd = Command::new(&counter);
    cmd.arg(DYN_INSTR_RUNS);
    for (k, v) in env {
        cmd.arg("-e").arg(format!("{k}={v}"));
    }
    let o = cmd.arg(exe).current_dir("/").env_clear().stdin(Stdio::null()).output().unwrap();
    let (out, err) = (String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    if o.status.code() == Some(2) {
        eprintln!("SKIP: {}", err.trim());
        return None;
    }
    assert!(o.status.success(), "exec_instr {} failed ({}): {err}", exe.display(), o.status);
    let median = out.split_whitespace().nth(2).and_then(|v| v.parse().ok());
    // GATE-HONEST-METRICS (#8144): `kinstr MIN MEDIAN MAX`, the kernel's instructions on the program's behalf.
    let kernel = out.lines().find_map(|l| l.strip_prefix("kinstr ")).and_then(|k| {
        let v: Vec<u64> = k.split_whitespace().filter_map(|x| x.parse().ok()).collect();
        (v.len() == 3).then(|| [v[0], v[1], v[2]])
    });
    Some((median.unwrap_or_else(|| panic!("unexpected output {out:?}")), kernel))
}

/// The system calls `exe` (staged in `lib`, [`dyn_stage`]) makes from its exec to its exit, as "nr arg0
/// arg1 arg3" words, traced with ptrace (oracle/start_syscalls.c, built with the host's compiler; the
/// products' path reaches the traced program only). `None`, with the reason printed, where ptrace is
/// not permitted.
fn start_calls(lib: &Path, exe: &Path) -> Option<Vec<[u64; 4]>> {
    start_calls_with(lib, exe, &[])
}

/// [`start_calls`] for `exe` run with the arguments `args` (none may hold `=`).
fn start_calls_with(lib: &Path, exe: &Path, args: &[&Path]) -> Option<Vec<[u64; 4]>> {
    let tracer = lib.join("start_syscalls");
    if !tracer.exists() {
        let st = Command::new("cc").args(["-O1", "-o"]).arg(&tracer).arg(root().join("crates/core/tests/oracle/start_syscalls.c")).status().expect("cc");
        assert!(st.success(), "oracle/start_syscalls.c does not build");
    }
    let o = Command::new(&tracer).arg(exe).args(args).arg(format!("LD_LIBRARY_PATH={}", lib.display())).current_dir("/").stdin(Stdio::null()).output().expect("start_syscalls");
    if o.status.code() == Some(121) || o.status.code() == Some(123) {
        eprintln!("SKIP: ptrace is not permitted here ({})", o.status);
        return None;
    }
    assert!(o.status.success(), "the traced {} failed ({})", exe.display(), o.status);
    let calls = String::from_utf8_lossy(&o.stdout)
        .lines()
        .map(|l| {
            let w: Vec<u64> = l.split_whitespace().map(|v| v.parse().expect("a number")).collect();
            [w[0], w[1], w[2], w[3]]
        })
        .collect();
    Some(calls)
}

/// DYN-START-QUICK, DYN-START-RING; no spec clause (cost of the products). A dynamic empty main started by
/// the products' interpreter makes none of the system calls its start does without: no `lseek` (a regular
/// file's size comes from the `fstat` the loader makes), no anonymous mapping smaller than a page (the
/// image views' buffers come from the loader's scratch arena), no `arch_prctl(ARCH_GET_FS)`
/// (`__libc_start_main` sees the loader's early start first) and no `rt_sigaction` (the internal
/// signal's handler waits for the first thread, D-20.1 as amended by owner ruling #7075). Skipped, with
/// the reason printed, where ptrace is not permitted.
#[test]
fn init_dynamic_empty_main_makes_no_removable_start_system_call() {
    const MMAP: u64 = 9;
    const LSEEK: u64 = 8;
    const RT_SIGACTION: u64 = 13;
    const ARCH_PRCTL: u64 = 158;
    let lib = dyn_stage("dyn-calls");
    let src = lib.join("empty.c");
    std::fs::write(&src, "int main(void) { return 0; }\n").unwrap();
    let exe = lib.join("empty_dyn");
    dyn_link(&lib, &src, &exe);
    let calls = start_calls(&lib, &exe);
    let _ = std::fs::remove_dir_all(&lib);
    let Some(calls) = calls else { return };
    eprintln!("dynamic empty main: {} system calls", calls.len());
    let count = |f: &dyn Fn(&[u64; 4]) -> bool| calls.iter().filter(|c| f(c)).count();
    assert_eq!(count(&|c| c[0] == LSEEK), 0, "lseek at start: a file size taken from lseek, not fstat");
    assert_eq!(count(&|c| c[0] == MMAP && c[3] & 0x20 != 0 && c[2] < 4096), 0, "an anonymous mapping under a page at start: the image views were not taken from the scratch arena");
    assert_eq!(count(&|c| c[0] == ARCH_PRCTL && c[1] == 0x1003), 0, "arch_prctl(ARCH_GET_FS) at start: __libc_start_main did not take the loader's early start first");
    assert_eq!(count(&|c| c[0] == RT_SIGACTION), 0, "rt_sigaction at start: the internal signal's handler was installed before any thread");
}

/// LD-START-MAPS-2 (D-27.92); no spec clause (cost of the products). The loader run as a command
/// (`ld.so PROGRAM`) maps the program from its headers, read with one `pread`, as a start maps a
/// dependency: no whole-file view of the program, whose release is a `munmap` of exactly the file's
/// length (a view in its own reservation is also trimmed by two more), and the program still runs to
/// its exit. Skipped, with the reason printed, where ptrace is not permitted.
#[test]
fn init_explicit_run_maps_the_program_without_a_whole_file_view() {
    const PREAD64: u64 = 17;
    const MUNMAP: u64 = 11;
    let lib = dyn_stage("dyn-explicit");
    let src = lib.join("empty.c");
    std::fs::write(&src, "int main(void) { return 0; }\n").unwrap();
    let exe = lib.join("empty_dyn");
    dyn_link(&lib, &src, &exe);
    let len = std::fs::metadata(&exe).unwrap().len();
    let calls = start_calls_with(&lib, &lib.join("ld-linux-x86-64.so.2"), &[&exe]);
    let _ = std::fs::remove_dir_all(&lib);
    let Some(calls) = calls else { return };
    let count = |f: &dyn Fn(&[u64; 4]) -> bool| calls.iter().filter(|c| f(c)).count();
    eprintln!("explicit run of an empty main: {} system calls, {} pread64, {} munmap", calls.len(), count(&|c| c[0] == PREAD64), count(&|c| c[0] == MUNMAP));
    assert_eq!(count(&|c| c[0] == MUNMAP && c[2] == len), 0, "a munmap of the program file's length ({len} bytes): the program was read through a whole-file view");
}

/// DYN-START-RING; no spec clause (cost of the products). The number of system calls three dynamic starts
/// make, from the exec to the exit: an empty main, a main calling into three libraries, and a main calling
/// `clock_gettime`. Each count may only go down: a bound is the count measured when it was set (lower it
/// when a change removes calls). `openat` is bounded apart, by the objects searched: each library
/// search tries the `glibc-hwcaps` subdirectories the CPU supports (one to three) before the directory
/// itself, so its count depends on the host's CPU level. Skipped, with the reason printed, where ptrace is
/// not permitted.
#[test]
fn init_dynamic_start_system_calls_stay_within_their_bounds() {
    const OPENAT: u64 = 257;
    // (program, its source, the libraries it links, the bound on its calls other than openat).
    const ROWS: [(&str, &str, usize, &str); 3] = [
        ("empty", "int main(void) { return 0; }\n", 0, "EMPTY_CALLS"),
        ("three", "int d1(void); int d2(void); int d3(void);\nint main(void) { return d1() + d2() + d3(); }\n", 3, "THREE_CALLS"),
        ("clock", "#include <time.h>\nint main(void) { struct timespec t; return clock_gettime(CLOCK_MONOTONIC, &t); }\n", 0, "CLOCK_CALLS"),
    ];
    let lib = dyn_stage("dyn-count");
    let mut over = Vec::new();
    for (name, text, nlibs, key) in ROWS {
        let bound = usize::try_from(bound_value(key)).expect("a bound that fits usize");
        let mut objs = Vec::new();
        for k in 1..=nlibs {
            let src = lib.join(format!("d{k}.c"));
            std::fs::write(&src, format!("int d{k}(void) {{ return 0; }}\n")).unwrap();
            let so = lib.join(format!("libd{k}.so"));
            let st = Command::new("cc").args(["-O1", "-shared", "-fPIC", "-nostdlib", "-o"]).arg(&so).arg(&src).status().expect("cc");
            assert!(st.success(), "{} does not build", src.display());
            objs.push(so);
        }
        let src = lib.join(format!("{name}.c"));
        std::fs::write(&src, text).unwrap();
        let exe = lib.join(name);
        dyn_link_with(&lib, &src, &exe, &objs);
        let Some(calls) = start_calls(&lib, &exe) else {
            let _ = std::fs::remove_dir_all(&lib);
            return;
        };
        let opens = calls.iter().filter(|c| c[0] == OPENAT).count();
        let rest = calls.len() - opens;
        // `/etc/ld.so.preload`, then per object searched (libc and the libraries) up to three
        // `glibc-hwcaps` levels and the directory.
        let open_bound = 1 + 4 * (nlibs + 1);
        report_bound(key, &format!("dynamic {name}, system calls besides openat"), u64::try_from(rest).unwrap_or(u64::MAX), u64::try_from(bound).unwrap_or(u64::MAX), "");
        skip_note::bounded(&format!("dynamic {name}, openat"), u64::try_from(opens).unwrap_or(u64::MAX), u64::try_from(open_bound).unwrap_or(u64::MAX), "");
        if rest > bound || opens > open_bound {
            over.push(format!("{name}: {rest} calls besides {opens} openat, over the bounds {bound} and {open_bound}"));
        }
    }
    let _ = std::fs::remove_dir_all(&lib);
    assert!(over.is_empty(), "a dynamic start makes more system calls than its bound (DYN-START-RING: the counts only go down): {over:?}");
}

/// DYN-START-PARITY; no spec clause (cost of the products). The user-mode instructions from exec to exit of a dynamic
/// empty main against the host C library's, per CPU model and profile: the `DYN_START_RATIO/<model>` rows of
/// tests/data/hot_text_bounds.tsv (the `*` row for a model without one), whose blocks hold the history.
#[test]
fn init_dynamic_empty_main_stays_within_its_instruction_bound() {
    let lib = dyn_stage("dyn-instr");
    let src = lib.join("empty.c");
    std::fs::write(&src, "int main(void) { return 0; }\n").unwrap();
    let (exe, reference) = (lib.join("empty_dyn"), lib.join("empty_ref"));
    dyn_link(&lib, &src, &exe);
    let st = Command::new("cc").args(["-O1", "-fPIE", "-pie", "-o"]).arg(&reference).arg(&src).status().expect("cc");
    assert!(st.success(), "the reference program does not build");
    let path = lib.display().to_string();
    let niji = exec_instr(&lib, &exe, &[("LD_LIBRARY_PATH", path.as_str())]);
    let host = exec_instr(&lib, &reference, &[]);
    let _ = std::fs::remove_dir_all(&lib);
    let (Some((niji, nk)), Some((host, hk))) = (niji, host) else { return };
    let cpu = std::fs::read_to_string("/proc/cpuinfo").unwrap_or_default();
    let model = cpu.lines().find_map(|l| l.strip_prefix("model name").and_then(|v| v.split_once(':')).map(|(_, m)| m.trim().to_owned())).unwrap_or_default();
    let p = profile_index();
    let profile = ["fast", "release"][p];
    let ratio = niji.saturating_mul(10_000).div_ceil(host.max(1));
    let bound = dyn_start_bounds(&model)[p];
    skip_note::bounded(&format!("dynamic empty main, {profile}, {model}"), ratio, bound, &format!("user-instruction ratio in 1/10000: {niji} user instructions, the host's C library {host}"));
    // #8144: the kernel's instructions, reported and not gated: their run-to-run spread is over 1%
    // ([`DYN_KERNEL_SPREAD`]).
    match (nk, hk) {
        (Some([a, m, z]), Some([ra, rm, rz])) => eprintln!(
            "dynamic empty main ({profile}): kernel instructions min / median / max of {DYN_INSTR_RUNS}: {a} / {m} / {z}, the host's C library {ra} / {rm} / {rz}; median ratio {}/10000; user + kernel median ratio {}/10000 (reported, not gated: {DYN_KERNEL_SPREAD})",
            m.saturating_mul(10_000) / rm.max(1),
            niji.saturating_add(m).saturating_mul(10_000) / host.saturating_add(rm).max(1)
        ),
        _ => {
            // Reported, so it must be there where the host lets this user count kernel events.
            let paranoid = std::fs::read_to_string("/proc/sys/kernel/perf_event_paranoid").ok().and_then(|v| v.trim().parse::<i64>().ok());
            assert!(paranoid.is_none_or(|v| v >= 2), "dynamic empty main: no kernel instruction count, but perf_event_paranoid is {paranoid:?} (exec_instr.c's kinstr counter lost?)");
            eprintln!("dynamic empty main: no kernel instruction counter here (perf_event_paranoid {paranoid:?})");
        }
    }
    assert!(
        niji.saturating_mul(10_000) <= bound.saturating_mul(host),
        "dynamic empty main ({profile}, {model}): {niji} user instructions against the host's C library's {host}, ratio {ratio}/10000 > {bound}/10000: the interpreter's or libc.so.6's start-up grew"
    );
    if ratio < bound.saturating_sub(bound / 10) {
        panic!("dynamic empty main ({profile}): ratio {ratio}/10000, more than 10% under {bound}/10000: tighten its DYN_START_RATIO row in tests/data/hot_text_bounds.tsv");
    }
}

#[test]
fn init_first_string_calls_after_printf_take_no_text_fault() {
    // RC1-FIRST: strlen, strncmp, memchr, memcmp and strcpy are in the hot group, so their first
    // calls after printf find their text mapped (main before the change: 2 faults on Zen 1 host).
    let r = root();
    assert!(r.join("target/niji/libc.a").exists(), "the products are missing: run `cargo xtask so`");
    let exe = private_oracle("page_faults_niji_strings");
    build(&exe);
    let s = faults(&exe, "strings");
    assert!(s == 0, "first string calls after printf: {s} page faults (string entry points left the hot group?)");
}

#[test]
fn init_second_bindtextdomain_gettext_takes_no_text_fault() {
    // No spec clause (layout of the products). COLDSTART-BINDTEXTDOMAIN-REBIND-2: the repeat
    // lookup's functions (the resolution cache's text compare, the hinted catalog search) are in
    // the hot group, so a same-directory rebind + dgettext after a first lookup finds its text
    // mapped (next before the change: 2 file-backed text faults on a Zen 1 host).
    let r = root();
    assert!(r.join("target/niji/libc.a").exists(), "the products are missing: run `cargo xtask so`");
    let exe = private_oracle("page_faults_niji_rebind");
    build(&exe);
    let s = faults(&exe, "rebind");
    assert!(s == 0, "second bindtextdomain + dgettext: {s} page faults (repeat-lookup functions left the hot group?)");
}

#[test]
fn init_first_mktime_after_localtime_r_takes_no_fault() {
    // No spec clause (cost of the products). The zone load checks the file and reads the clock, so
    // the first mktime after localtime_r makes no system call and touches no new page: its
    // once-a-second check is one vDSO `time` read (D-23.6).
    if !Path::new("/usr/share/zoneinfo/America/New_York").exists() {
        eprintln!("skipped: no /usr/share/zoneinfo/America/New_York on this host");
        return;
    }
    let r = root();
    assert!(r.join("target/niji/libc.a").exists(), "the products are missing: run `cargo xtask so`");
    let exe = private_oracle("page_faults_niji_mktime");
    build(&exe);
    let s = faults(&exe, "mktime");
    assert!(s == 0, "first mktime after localtime_r: {s} page faults (more text on the first implicit tzset than its one clock read?)");
}

/// [`check_whole_count`]'s hint for the two localtime modes.
const LOCALTIME_HINT: &str = "zone-load or mktime text left the hot group, or start-up grew?";

/// 0 for products of the `fast` profile, 1 for `release`: the directory the products' start-up lists
/// marker names (`target/product/<profile>`, see [`generated_list`]).
fn profile_index() -> usize {
    let dir = generated_list("");
    let name = dir.components().next_back().map(|c| c.as_os_str().to_string_lossy().into_owned()).unwrap_or_default();
    match name.as_str() {
        "fast" => 0,
        "release" => 1,
        other => panic!("target/niji/.hot-lists names products of profile {other:?}, want fast or release"),
    }
}

/// The switch that makes the runtime fault bounds blocking: `NIJI_FAULT_BOUNDS=enforce` (the release ratchet).
const FAULT_BOUNDS_ENV: &str = "NIJI_FAULT_BOUNDS";

/// LAYOUT-BYTE-BUDGETS-2 (D-X.136, owner ruling R2): a runtime fault bound is a release metric, not the per-story
/// gate (that is the link map's WINDOW-BIN-BYTES contract, checked by every `cargo xtask so`). A bound that does not
/// hold prints a `FAULT-COUNT REPORT` line and the test goes on; with [`FAULT_BOUNDS_ENV`]`=enforce` it fails.
fn fault_bound(holds: bool, msg: &str) {
    if holds {
        return;
    }
    if std::env::var(FAULT_BOUNDS_ENV).is_ok_and(|v| v == "enforce") {
        panic!("{msg}");
    }
    eprintln!("FAULT-COUNT REPORT (non-blocking, D-X.136; {FAULT_BOUNDS_ENV}=enforce makes it fail): {msg}");
}

#[test]
fn init_first_localtime_r_and_mktime_stay_within_their_combined_page_fault_bound() {
    // No spec clause (cost of the products). PERF-ZONE-LOAD-FAULTS-2.
    if !Path::new("/usr/share/zoneinfo/America/New_York").exists() {
        eprintln!("skipped: no /usr/share/zoneinfo/America/New_York on this host");
        return;
    }
    let r = root();
    assert!(r.join("target/niji/libc.a").exists(), "the products are missing: run `cargo xtask so`");
    let exe = private_oracle("page_faults_niji_localtime_mktime");
    build(&exe);
    let s = faults(&exe, "localtime_mktime");
    let Some(reference) = reference_probe(false) else { return };
    check_ratio("start-up + first localtime_r + first mktime", s, faults(&reference, "localtime_mktime"), ratio_bounds("LOCALTIME_MKTIME_RATIO"), LOCALTIME_HINT);
}

#[test]
fn init_first_localtime_r_stays_within_its_page_fault_bound() {
    // No spec clause (cost of the products). PERF-ZONE-LOAD-FAULTS: the zone load makes one
    // allocation per table, each sized once, so it touches few heap regions.
    if !Path::new("/usr/share/zoneinfo/America/New_York").exists() {
        eprintln!("skipped: no /usr/share/zoneinfo/America/New_York on this host");
        return;
    }
    let r = root();
    assert!(r.join("target/niji/libc.a").exists(), "the products are missing: run `cargo xtask so`");
    let exe = private_oracle("page_faults_niji_localtime");
    build(&exe);
    let s = faults(&exe, "localtime");
    let Some(reference) = reference_probe(false) else { return };
    check_ratio("start-up + first localtime_r", s, faults(&reference, "localtime"), ratio_bounds("LOCALTIME_RATIO"), LOCALTIME_HINT);
}

#[test]
fn init_first_float_conversion_stays_within_its_page_fault_bound() {
    // No spec clause (cost of the products): the common float conversion keeps a small frame.
    let r = root();
    assert!(r.join("target/niji/libc.a").exists(), "the products are missing: run `cargo xtask so`");
    let exe = private_oracle("page_faults_niji_float");
    build(&exe);
    let s = faults(&exe, "float");
    let Some(reference) = reference_probe(false) else { return };
    check_ratio("first %.2f", s, faults(&reference, "float"), ratio_bounds("FLOAT_RATIO"), "a large stack frame back on the float path?");
}

#[test]
fn init_coreutils_shaped_program_stays_within_its_page_fault_bound() {
    // HOTTEXT-FAULT-TEST: the hot-text list is regenerated from traces; PRINTF-LOOP-FAULTS found it
    // stale for the coreutils printf (text 14 -> 17 pages, +6.7% faults per exec in the printf-loop
    // workload) and only wl_count saw it. This program runs the functions such a tool runs, so a
    // list that no longer covers them fails here, in the direct tier.
    let r = root();
    assert!(r.join("target/niji/libc.a").exists(), "the products are missing: run `cargo xtask so`");
    let all = Command::new("locale").arg("-a").output().expect("locale -a");
    assert!(String::from_utf8_lossy(&all.stdout).lines().any(|l| l == "en_US.utf8"), "en_US.UTF-8 is not installed (locale-gen en_US.UTF-8)");
    let exe = private_oracle("page_faults_niji_tool");
    build(&exe);
    let t = faults(&exe, "tool");
    let Some(reference) = reference_probe(false) else { return };
    check_ratio("coreutils-shaped program", t, faults(&reference, "tool"), ratio_bounds("TOOL_RATIO"), "the coreutils-shaped mode left the traced hot group? see target/product/<profile>/trace.log");
}

#[test]
fn init_fork_child_stays_within_its_page_fault_bound() {
    // No spec clause (layout of the products): the fork child's text path is grouped in the hot
    // text, so a child that only exits faults on few text windows.
    let r = root();
    assert!(r.join("target/niji/libc.a").exists(), "the products are missing: run `cargo xtask so`");
    let exe = private_oracle("page_faults_niji_fork");
    build(&exe);
    let f = faults(&exe, "fork");
    let Some(reference) = reference_probe(false) else { return };
    check_ratio("fork child", f, faults(&reference, "fork"), ratio_bounds("FORK_RATIO"), "fork path left the traced hot group? see target/product/<profile>/trace.log");
}

/// HOTTEXT-COLD-STARTUP: start-up's machine entry points (each in its own `.text.<f>` section of
/// its `.S` file) and its `#[cold]` functions (rustc's `.text.unlikely.<f>`) are in the hot group
/// of `libc.a`. Outside it, they sat in windows that moved with unrelated code (a 0-60 KiB `.text`
/// pad moved the startup / setlocale / tool counts by 1-3 faults).
/// HOTTEXT-ASM-ORDER: the string and memory kernels of scan.S and fold.S (each in its own
/// `.text.<f>` section since then; in plain `.text` they landed after the whole hot group) are
/// grouped too: strncmp, the memchr entry gates, the strcpy family, memcmp, memmove and memset.
/// No spec clause (layout of the products).
#[test]
fn init_cold_startup_functions_are_grouped() {
    let out = Command::new("readelf").arg("-SW").arg(root().join("target/niji/libc.a")).output().expect("readelf");
    let sections = String::from_utf8_lossy(&out.stdout).into_owned();
    let grouped: Vec<&str> = sections
        .lines()
        .filter_map(|l| l.split_once("] ").map(|(_, a)| a))
        .filter_map(|a| a.strip_prefix(".text.sorted.h"))
        .filter_map(|a| a.split_whitespace().next())
        .collect();
    for f in [
        "niji_machine_set_scan_level",
        "niji_machine_env_find",
        "niji_machine_strlen",
        "niji_machine_vcall3",
        "13niji_boundary3cpu9init_with",
        "niji_machine_strncmp",
        "niji_machine_memchr_entry",
        "niji_machine_strcpy",
        "niji_machine_compare",
        "niji_machine_memmove",
        "niji_machine_memset",
    ] {
        assert!(
            grouped.iter().any(|s| s.split_once('.').is_some_and(|(_, name)| name == f || name.ends_with(f))),
            "{f}: not in the hot group of libc.a (its own section? in this build's traced hot-text.list?)"
        );
    }
    // HOTTEXT-STARTUP-COMPLETE: the first Rust function of start-up (generic since the run-path
    // change: `start::<false>`, 5.1 KiB) and the IRELATIVE pass. Outside the group, `start` sat in
    // cold `.text` and crossed a 64 KiB window when code before it grew (one more start-up fault).
    // `start::<false>` itself: `_RINvNtCs<crate hash>_` then the path and `E` (closures and callers
    // that carry `start::<false>` as a type argument, grouped or not, name other functions; plant
    // start-key-removed). The release profile inlines `apply_irelative` into `start`: every section
    // of it present must be grouped (the name's end: its closures are other functions).
    let f = "13niji_boundary7runtime5startKb0_E";
    assert!(
        grouped.iter().any(|s| {
            s.split_once('.').and_then(|(_, name)| name.strip_prefix("_RINvNtCs")).and_then(|r| r.split_once('_')).is_some_and(|(_, r)| r.starts_with(f))
        }),
        "{f}: not in the hot group of libc.a (renamed or generic? not reached by this build's trace?)"
    );
    for l in sections.lines().filter_map(|l| l.split_once("] ").map(|(_, a)| a)) {
        let s = l.split_whitespace().next().unwrap_or("");
        if s.starts_with(".text.") && s.ends_with("13niji_boundary7runtime15apply_irelative") {
            assert!(s.starts_with(".text.sorted.h"), "{s}: apply_irelative is not in the hot group of libc.a (not reached by this build's trace?)");
        }
    }
    // NSCACHE-SECOND-LOOKUP: the name-service cache's attach and hit paths (p_nss): outside the
    // group the second lookup of a process took 4 more text faults. Which of them keep a section of
    // their own depends on the profile (the release build inlines region_path, stamp_files and
    // Table::get into attach's closure), so: every section of one of them is in the group, and at
    // least two are present.
    let text: Vec<&str> = sections
        .lines()
        .filter_map(|l| l.split_once("] ").map(|(_, a)| a))
        .filter_map(|a| a.strip_prefix(".text."))
        .filter_map(|a| a.split_whitespace().next())
        .collect();
    let mut seen = 0;
    for f in ["7NsCache11region_path", "7NsCache6attach", "6Memory10map_shared", "5Table11stamp_files", "5Table3get"] {
        for s in text.iter().filter(|s| s.contains(f)) {
            assert!(s.starts_with("sorted.h"), "{f}: section .text.{s} is not in the hot group of libc.a (in this build's traced hot-text.list?)");
            seen += 1;
        }
    }
    assert!(seen >= 2, "name-service cache attach path: {seen} sections found in libc.a (renamed? update the names above)");
}

/// The address range of a linked program's start-up and hot text, from its GNU ld map: the
/// input sections `.text.startup*` (`_start`, entry.S) and `.text.sorted.h*` (the hot group),
/// which the default script places next to each other. `(lo, hi)`, hi exclusive.
fn hot_text_range(map: &str) -> (u64, u64) {
    let hex = |s: &str| s.strip_prefix("0x").and_then(|h| u64::from_str_radix(h, 16).ok());
    let lines: Vec<&str> = map.lines().skip_while(|l| !l.starts_with("Linker script and memory map")).collect();
    let (mut lo, mut hi) = (u64::MAX, 0);
    for (i, l) in lines.iter().enumerate() {
        let Some(t) = l.strip_prefix(' ') else { continue };
        if !(t.starts_with(".text.sorted.h") || t.starts_with(".text.startup")) {
            continue;
        }
        let mut w: Vec<&str> = t.split_whitespace().skip(1).collect();
        if w.is_empty() {
            w = lines.get(i.saturating_add(1)).map(|n| n.split_whitespace().collect()).unwrap_or_default();
        }
        if let (Some(a), Some(s)) = (w.first().and_then(|x| hex(x)), w.get(1).and_then(|x| hex(x)))
            && a != 0 && s != 0 {
                lo = lo.min(a);
                hi = hi.max(a.saturating_add(s));
            }
    }
    (lo, hi)
}

/// STARTUP-FAULTS-RESTORE: the functions every static process runs before `main` lie inside the
/// hot text range of a linked program, a check that does not depend on fault counts. When
/// DL-BOOT-RELOC-7 made `runtime::start` generic, its list key went dead and `start::<false>`
/// and `apply_irelative` ran from two 64 KiB windows of cold `.text` (two more faults), which
/// fitted inside the count bounds' slack. Required: `_start`, `__libc_start_main` and
/// `start::<false>`; `apply_irelative` and `niji_rt::start::program` when the program references
/// their out-of-line copy (release inlines both; fast inlines `program` at its start-up call but
/// keeps an unreferenced copy, whose list key regen drops). No spec clause (layout of the products).
#[test]
fn init_startup_path_lies_in_the_hot_text_range() {
    let dir = std::env::temp_dir().join(format!("niji-hot-range-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let (exe, map) = (dir.join("page_faults"), dir.join("page_faults.map"));
    build_with(&exe, &[&format!("-Wl,-Map={}", map.display())]);
    let (lo, hi) = hot_text_range(&std::fs::read_to_string(&map).expect("link map"));
    let out = Command::new("nm").arg(&exe).output().expect("nm");
    assert!(lo < hi, "no .text.startup / .text.sorted.h* input sections in the link map");
    // A v0 name after its crate hash: `_R<prefix>Cs<hash>_<rest>` -> `<rest>`.
    let path = |name: &str, prefix: &str| name.strip_prefix(prefix).and_then(|r| r.split_once('_')).map(|(_, r)| r.to_string());
    let mut found = std::collections::BTreeMap::new();
    for l in String::from_utf8_lossy(&out.stdout).lines() {
        let w: Vec<&str> = l.split_whitespace().collect();
        let [addr, kind, name] = w[..] else { continue };
        // `W`: the products' public functions are weak (`__libc_start_main`).
        if !matches!(kind, "T" | "t" | "W" | "w") {
            continue;
        }
        let name = name.split(".llvm.").next().unwrap_or(name);
        let which = match name {
            "_start" => "_start",
            "__libc_start_main" => "__libc_start_main",
            _ if path(name, "_RINvNtCs").is_some_and(|r| r.starts_with("13niji_boundary7runtime5startKb0_E")) => "runtime::start::<false>",
            _ if path(name, "_RNvNtCs").is_some_and(|r| r == "13niji_boundary7runtime15apply_irelative") => "runtime::apply_irelative",
            _ if path(name, "_RNvNtCs").is_some_and(|r| r == "7niji_rt5start7program") => "niji_rt::start::program",
            _ => continue,
        };
        found.insert(which, u64::from_str_radix(addr, 16).expect("nm address"));
    }
    eprintln!("hot text {lo:#x}..{hi:#x}; start-up functions {found:x?}");
    const REQUIRED: [&str; 3] = ["_start", "__libc_start_main", "runtime::start::<false>"];
    for f in REQUIRED {
        assert!(found.contains_key(f), "{f}: not found in the linked program (renamed? update this test)");
    }
    // An optional function outside the hot range counts only if an instruction names its address
    // (a call, a tail jump, a pointer load). The fast profile inlines `start::program` into the
    // start-up path but keeps an out-of-line copy for other users in its object; with no
    // reference that copy never runs, so where it lies costs no fault. Disassembled only when
    // needed (an optional function outside the range).
    let outside = |a: &u64| !(lo..hi).contains(a);
    let disasm = if found.iter().any(|(f, a)| !REQUIRED.contains(f) && outside(a)) {
        let d = Command::new("objdump").args(["-d", "--no-show-raw-insn"]).arg(&exe).output().expect("objdump");
        assert!(d.status.success(), "objdump -d failed");
        String::from_utf8_lossy(&d.stdout).into_owned()
    } else {
        String::new()
    };
    let _ = std::fs::remove_dir_all(&dir);
    // A label line reads `0000000000764f80 <name>:`; a reference reads `call   764f80 <name>`.
    let referenced = |a: u64| {
        let operand = format!(" {a:x} <");
        disasm.lines().any(|l| l.contains(&operand))
    };
    for (f, a) in &found {
        if REQUIRED.contains(f) || referenced(*a) {
            assert!(!outside(a), "{f} at {a:#x}: outside the hot text {lo:#x}..{hi:#x} (not reached by this build's trace? see target/product/<profile>/trace.log)");
        } else if outside(a) {
            eprintln!("{f} at {a:#x}: outside the hot text, but nothing in the program references it (inlined; never runs)");
        }
    }
}

#[test]
fn harness_staged_copy_execs_while_other_threads_spawn() {
    // HOTTEXT-ETXTBSY: no spec clause (it checks this file's harness, `stage`). Four threads spawn
    // programs without pause while this one stages copies and execs each at once, as `faults`
    // does while the other tests of this file spawn cc and their programs. Any exec that fails
    // (ETXTBSY: a spawned child still held the copy's write fd) fails the test.
    use std::sync::atomic::AtomicBool;
    let src = ["/usr/bin/true", "/bin/true"].iter().map(Path::new).find(|p| p.exists()).expect("no true program");
    let dir = PathBuf::from(format!("/tmp/niji-hot-text-etxtbsy-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let stop = AtomicBool::new(false);
    let failures = std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| {
                while !stop.load(Ordering::Relaxed) {
                    let _ = Command::new(src).stdin(Stdio::null()).status();
                }
            });
        }
        let mut failures = Vec::new();
        for i in 0..500 {
            let run = dir.join(format!("t{i}"));
            stage(src, &run);
            match Command::new(&run).stdin(Stdio::null()).status() {
                Ok(st) if st.success() => {}
                other => failures.push(format!("copy {i}: {other:?}")),
            }
            let _ = std::fs::remove_file(&run);
        }
        stop.store(true, Ordering::Relaxed);
        failures
    });
    let _ = std::fs::remove_dir_all(&dir);
    assert!(failures.is_empty(), "staged copies failed to exec while other threads spawned ({} of 500): {:?}", failures.len(), &failures[..failures.len().min(3)]);
}

/// STARTUP-READ-CONSTANTS: the names start-up reads (`niji_boundary::startup_names`) sit in
/// one `.rodata1` section of a static program, inside one 64 KiB fault-around window, so
/// unrelated code growth cannot split them over two windows; and `Vdso::parse` has no jump
/// table (its `.rodata.<f>` was the other start-up read that moved with the code).
#[test]
fn init_startup_names_sit_in_one_window() {
    let dir = PathBuf::from(format!("/tmp/niji-startup-names-{:010}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (exe, map) = (dir.join("p"), dir.join("p.map"));
    let r = root();
    let st = Command::new("cc")
        .args(["-std=gnu17", "-O1", "-static", "-nostdlib", "-fno-builtin"])
        .arg(r.join("target/niji/niji-crt1.o"))
        .arg(r.join("crates/core/tests/oracle/page_faults.c"))
        .arg(r.join("target/niji/libc.a"))
        .arg("-lgcc")
        .arg(format!("-Wl,-Map,{}", map.display()))
        .arg("-o")
        .arg(&exe)
        .status()
        .expect("cc");
    assert!(st.success(), "page_faults.c does not link against the products");
    let out = Command::new("readelf").arg("-SW").arg(&exe).output().expect("readelf");
    let sections = String::from_utf8_lossy(&out.stdout).into_owned();
    let map = std::fs::read_to_string(&map).unwrap();
    let nm = Command::new("nm").arg(&exe).output().expect("nm");
    let names_at = String::from_utf8_lossy(&nm.stdout)
        .lines()
        .find(|l| l.contains("13startup_names13STARTUP_NAMES"))
        .and_then(|l| u64::from_str_radix(l.split_whitespace().next()?, 16).ok());
    let _ = std::fs::remove_dir_all(&dir);
    // "  [n] .rodata1 PROGBITS <addr> <off> <size> ..."
    let f: Vec<&str> = sections
        .lines()
        .find_map(|l| l.split_once("] ").map(|(_, a)| a).filter(|a| a.starts_with(".rodata1 ")))
        .unwrap_or_else(|| panic!("startup names: no .rodata1 section in the program (STARTUP_NAMES not renamed?)"))
        .split_whitespace()
        .collect();
    let addr = u64::from_str_radix(f[2], 16).unwrap();
    let size = u64::from_str_radix(f[4], 16).unwrap();
    eprintln!("startup names: .rodata1 at {addr:#x}, {size} bytes");
    // D-X.62: .rodata1 holds the start-up read-only data group (STARTUP_NAMES among it), at most one window.
    assert!(size > 0 && size <= 65536, "startup names: .rodata1 holds {size} bytes, want the start-up group of at most one 64 KiB window");
    assert_eq!(addr >> 16, (addr + size - 1) >> 16, "startup names: .rodata1 {addr:#x}+{size} crosses a 64 KiB window");
    let at = names_at.unwrap_or_else(|| panic!("startup names: no STARTUP_NAMES symbol in the program"));
    assert!(addr <= at && at < addr + size, "startup names: STARTUP_NAMES at {at:#x} is not in .rodata1");
    assert!(!map.lines().any(|l| l.contains(".rodata.") && l.contains("Vdso5parse")), "startup names: Vdso::parse has a .rodata table again");
}

/// A static's symbol without the tails the compiler may add to it: ThinLTO's promotion suffix
/// (`<sym>.llvm.<n>`) and a split part number (`<sym>.<n>`), the same tails
/// `xtask/src/coldbss.rs` drops before matching sections.
fn symbol_stem(name: &str) -> &str {
    let name = name.split_once(".llvm.").map_or(name, |(s, _)| s);
    match name.rsplit_once('.') {
        Some((s, n)) if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => s,
        _ => name,
    }
}

/// STARTUP-FAULTS-RESTORE (D-X.53): the small statics that start-up writes first sit in `.data1`
/// in libc.a (`xtask/src/coldbss.rs::move_startup_state`), so the linker puts them on one page
/// next to `.bss`. Each one is worth at most one fault, which the count bounds' +1 slack lets
/// through, so this checks the placement itself. No spec clause (layout of the products).
#[test]
fn init_startup_state_statics_are_in_data1() {
    let out = Command::new("objdump").arg("-t").arg(root().join("target/niji/libc.a")).output().expect("objdump");
    let table = String::from_utf8_lossy(&out.stdout).into_owned();
    for suffix in [
        "13niji_boundary7process10AUXV_WORDS",
        "13niji_boundary3sys12SYSINFO_EHDR",
        "13niji_boundary3cpu14AVX2_ERMS_FROM",
        "13niji_boundary3cpu12AVX2_ERMS_TO",
        "11niji_legacy13global_locale6GLOBAL",
        "11niji_legacy13global_locale4LOCK",
        "11niji_legacy7nscache7NSCACHE",
    ] {
        let sections: Vec<&str> = table
            .lines()
            .filter(|l| l.split_whitespace().last().is_some_and(|n| symbol_stem(n.rsplit_once(".llvm.").map_or(n, |(s, _)| s)).ends_with(suffix)))
            // `<value> <flags> <section>\t<size> [.hidden ]<name>`
            .filter_map(|l| l.split_once('\t').and_then(|(a, _)| a.split_whitespace().last()))
            .filter(|s| *s != "*UND*")
            .collect();
        assert!(!sections.is_empty(), "start-up state: no definition of *{suffix} in libc.a (renamed? update xtask/src/coldbss.rs and this test)");
        assert!(sections.iter().all(|s| *s == ".data1"), "start-up state: *{suffix} is in {sections:?}, want .data1 (move_startup_state not applied?)");
    }
}

/// The overflow-ID cache (`niji::time::OVERFLOW_UID`) is zero-initialised first-use `localtime`
/// state (`phase! { first_use(localtime), zeroed }`): `xtask/src/coldbss.rs::move_startup_state`
/// places it in the first-call cluster (`.lbss`, or `.data1` outside the lead member) instead of
/// a `.bss.*` page of its own, which would add two faults to the first `localtime_r` inside a user
/// namespace (within `LOCALTIME_RATIO`'s slack). no spec clause (layout of the products).
#[test]
fn init_localtime_overflow_uid_is_in_the_first_use_cluster() {
    let report = std::fs::read_to_string(generated_list("startup-state.tsv")).expect("startup-state.tsv");
    let phase_section = ".bss.niji.phase.use.4localtime.niji::time::OVERFLOW_UID";
    let placed: Vec<&str> = report
        .lines()
        .filter_map(|l| {
            let mut f = l.split('\t');
            let (_, section, dest) = (f.next()?, f.next()?, f.next()?);
            (section == phase_section).then_some(dest)
        })
        .collect();
    assert!(
        !placed.is_empty() && placed.iter().all(|d| *d == ".lbss" || *d == ".data1"),
        "localtime state: {phase_section} is not placed in .lbss/.data1 in startup-state.tsv (got {placed:?})"
    );

    let out = Command::new("objdump").arg("-t").arg(root().join("target/niji/libc.a")).output().expect("objdump");
    assert!(out.status.success(), "objdump -t libc.a: {}", String::from_utf8_lossy(&out.stderr));
    let table = String::from_utf8_lossy(&out.stdout).into_owned();
    let suffix = "4niji4time12OVERFLOW_UID";
    let sections: Vec<&str> = table
        .lines()
        .filter(|l| l.split_whitespace().last().is_some_and(|n| symbol_stem(n).ends_with(suffix)))
        // `<value> <flags> <section>\t<size> [.hidden ]<name>`
        .filter_map(|l| l.split_once('\t').and_then(|(a, _)| a.split_whitespace().last()))
        .filter(|s| *s != "*UND*")
        .collect();
    assert!(!sections.is_empty(), "localtime state: no definition of *{suffix} in libc.a");
    assert!(
        sections.iter().all(|s| *s == ".lbss" || *s == ".data1"),
        "localtime state: *{suffix} is in {sections:?}, want .lbss or .data1 (missing phase! declaration?)"
    );
}

/// The kernel's fault-around window (64 KiB on the reference hosts): a static program's first text
/// fault maps the 16 pages from the start of its executable segment.
const FIRST_WINDOW: u64 = 0x10000;

/// LAYOUT-FIRST-WINDOW (D-X pending record; #5026, #5096): the start-up group (the start file's
/// `.text.startup*`, the start-up tier of `hot-text.list` and the keys of `hot-text.first-window`,
/// which `cargo xtask so` links right after that tier) ends inside the first fault-around window of
/// the probe, and `niji_sys_fstat` with it. When a 0x240-byte start-up growth moved fstat to
/// 0x418040, one page past the window 0x408000..0x417fff, the release tool, locale, localtime and
/// localtime_mktime probes each took one more text fault, inside their bounds' slack. Prints the
/// margin. No spec clause (layout of the products).
#[test]
fn init_startup_group_ends_inside_the_first_fault_around_window() {
    let r = root();
    assert!(r.join("target/niji/libc.a").exists(), "the products are missing: run `cargo xtask so`");
    let dir = std::env::temp_dir().join(format!("niji-first-window-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let map = link_map(&dir, &r.join("target/niji/niji-crt1.o"));
    let ph = Command::new("readelf").arg("-lW").arg(dir.join("page_faults")).output().expect("readelf -lW");
    let _ = std::fs::remove_dir_all(&dir);
    // `LOAD off vaddr paddr filesz memsz flags align`, flags as separate words (`R E`); the
    // executable one starts the text mapping.
    let seg = String::from_utf8_lossy(&ph.stdout)
        .lines()
        .map(|l| l.split_whitespace().collect::<Vec<_>>())
        .find(|w| w.first() == Some(&"LOAD") && w.get(6..).is_some_and(|f| f.contains(&"E") || f.contains(&"RE")))
        .and_then(|w| u64::from_str_radix(w[2].trim_start_matches("0x"), 16).ok())
        .expect("no executable LOAD segment in the probe");
    let (start, end) = (seg & !0xfff, (seg & !0xfff) + FIRST_WINDOW);
    // LAYOUT-WINDOW-BINS slice 2 (D-X.103): the start-up group is the start file's `.text.startup*` and
    // the head window bin (bin 0, members and fillers), which holds every section the `true` mode runs.
    let inputs = text_inputs(&map);
    let group_end = inputs.iter().filter(|(n, _, s, _)| *s > 0 && (n.starts_with(".text.startup") || bin_of(n) == Some(0))).map(|(_, a, s, _)| a + s).max().expect("no start-up group in the link map");
    // Bytes left in the window; negative when the group ends past it.
    let margin = i128::from(end) - i128::from(group_end);
    eprintln!("first window {start:#x}..{end:#x}: start-up group (head bin) ends {group_end:#x}, margin {margin} bytes");
    assert!(
        group_end <= end,
        "FIRST-WINDOW margin: the head window bin ends {group_end:#x}, {} bytes past the first fault-around window {start:#x}..{end:#x}: every probe takes one more text fault; the head bin's room (xtask/src/bins.rs HEAD_ROOM) no longer covers what precedes the group, never raise this window",
        -margin
    );
}

/// The window bin of a grouped section name `.text.sorted.h9<bin, 2><0|1><place, 5>.<f>`
/// (xtask/src/bins.rs `section`); `None` for any other name.
fn bin_of(name: &str) -> Option<usize> {
    let d = name.strip_prefix(".text.sorted.h9")?;
    let digits = d.bytes().take_while(u8::is_ascii_digit).count();
    if digits != 8 {
        return None;
    }
    d[..2].parse().ok()
}

/// The bins of this build's plan (`layout-bins.tsv` next to its list) that some counted `page_faults`
/// mode touches: every one of them after the head bin starts on a 64 KiB boundary.
fn counted_bins() -> std::collections::BTreeSet<usize> {
    let tsv = std::fs::read_to_string(generated_list("layout-bins.tsv")).expect("layout-bins.tsv (cargo xtask so writes it)");
    tsv.lines()
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            (f.len() == 4 && f[3] != "-" && f[3] != "cold").then(|| f[0].parse().expect("layout-bins.tsv: bin"))
        })
        .collect()
}

/// The address range of each counted window bin in a link map, members and fillers: (bin, lo, hi), hi
/// exclusive.
fn bin_ranges(map: &str) -> Vec<(usize, u64, u64)> {
    let counted = counted_bins();
    assert!(counted.len() >= 2, "layout-bins.tsv: {} counted bins, want the head bin and more", counted.len());
    let mut out: std::collections::BTreeMap<usize, (u64, u64)> = std::collections::BTreeMap::new();
    for (n, a, s, _) in text_inputs(map) {
        if let Some(b) = bin_of(&n).filter(|b| s > 0 && counted.contains(b)) {
            let e = out.entry(b).or_insert((u64::MAX, 0));
            e.0 = e.0.min(a);
            e.1 = e.1.max(a.saturating_add(s));
        }
    }
    let missing: Vec<&usize> = counted.iter().filter(|b| !out.contains_key(b)).collect();
    assert!(missing.is_empty(), "counted window bins {missing:?} of layout-bins.tsv have no section in the probe's link (the plan's names not applied?)");
    out.into_iter().map(|(b, (lo, hi))| (b, lo, hi)).collect()
}

/// The start file's empty section that ends the window bins (xtask/src/bins.rs `GROUP_END`).
const GROUP_END: &str = ".text.sorted.h9z.niji_group_end";

/// The window-bin structure of a linked probe: every counted bin after the head one starts on a 64 KiB
/// boundary, and every counted bin of at most 64 KiB lies inside one window. GROUP-END
/// (LAYOUT-WINDOW-BINS-5): the start file's [`GROUP_END`] follows every bin and sits on a 64 KiB boundary, so
/// the program's own text after the group (the probe's `main`) starts there, not across the last bin's
/// window (start-up read 12 against 11 when `main` spanned two windows).
fn bin_window_errors(map: &str) -> Vec<String> {
    let mut bad = Vec::new();
    let inputs = text_inputs(map);
    match inputs.iter().position(|s| s.0 == GROUP_END) {
        None => bad.push(format!("GROUP-END: no {GROUP_END} input in .text (niji-crt1.o built without it?)")),
        Some(e) => {
            if !inputs[e].1.is_multiple_of(0x10000) {
                bad.push(format!("GROUP-END: {GROUP_END} at {:#x}, not on a 64 KiB boundary", inputs[e].1));
            }
            let late: Vec<&str> = inputs[e..].iter().filter(|s| s.2 > 0 && bin_of(&s.0).is_some()).map(|s| s.0.as_str()).collect();
            if !late.is_empty() {
                bad.push(format!("GROUP-END: window-bin sections after {GROUP_END}: {late:?}"));
            }
        }
    }
    for (b, lo, hi) in bin_ranges(map) {
        if b > 0 && lo % 0x10000 != 0 {
            bad.push(format!("BIN-WINDOW: bin {b} starts at {lo:#x}, not on a 64 KiB boundary (its first member's alignment missing?)"));
        }
        if hi.saturating_sub(lo) <= 0x10000 && lo >> 16 != hi.saturating_sub(1) >> 16 && b > 0 {
            bad.push(format!("BIN-WINDOW: bin {b} at {lo:#x}..{hi:#x} straddles a 64 KiB window"));
        }
    }
    bad
}

/// The input sections of the `.text` output section of a GNU ld map, in address order:
/// (name, address, size, file). A long name sits alone on its line, the rest on the next.
fn text_inputs(map: &str) -> Vec<(String, u64, u64, String)> {
    output_inputs(map, ".text")
}

/// The input sections of output section `output` of a GNU ld map, as [`text_inputs`].
fn output_inputs(map: &str, output: &str) -> Vec<(String, u64, u64, String)> {
    let hex = |s: &str| s.strip_prefix("0x").and_then(|h| u64::from_str_radix(h, 16).ok());
    let lines: Vec<&str> = map.lines().skip_while(|l| !l.starts_with("Linker script and memory map")).collect();
    let start = lines.iter().position(|l| l.split_whitespace().next() == Some(output) && !l.starts_with(' ')).unwrap_or_else(|| panic!("no {output} output section in the link map"));
    let mut out = Vec::new();
    for (i, l) in lines.iter().enumerate().skip(start.saturating_add(1)) {
        if !l.is_empty() && !l.starts_with(' ') {
            break;
        }
        let Some(t) = l.strip_prefix(' ') else { continue };
        if !t.starts_with('.') {
            continue;
        }
        let mut w: Vec<&str> = t.split_whitespace().collect();
        let name = w.remove(0).to_string();
        if w.is_empty() {
            w = lines.get(i.saturating_add(1)).map(|n| n.split_whitespace().collect()).unwrap_or_default();
        }
        if let (Some(a), Some(s), Some(f)) = (w.first().and_then(|x| hex(x)), w.get(1).and_then(|x| hex(x)), w.get(2)) {
            out.push((name, a, s, (*f).to_string()));
        }
    }
    out
}

/// The probe linked with a `-Map`; returns the map's text.
fn link_map(dir: &Path, crt1: &Path) -> String {
    let (exe, map) = (dir.join("page_faults"), dir.join("page_faults.map"));
    build_crt1(&exe, &[&format!("-Wl,-Map={}", map.display())], crt1);
    std::fs::read_to_string(&map).expect("link map")
}

/// LAYOUT-TEXT-PIN (D-X.63): TEXT-PREFIX. No input section of `libc.a` lies between the start of
/// `.text` and the hot group: rustc puts `#[cold]` functions in `.text.unlikely.<f>` (and a function
/// named `exit` in `.text.exit`), which GNU ld places ahead of the group, so any cold function added
/// anywhere in the library moved every 64 KiB window boundary inside the group (mktime 0 -> 1, start-up
/// text 5 -> 4 in LAYOUT-STABILITY-RETHINK's pad matrix). `cargo xtask so` renames them out of those
/// patterns. The start file's own `.text.startup._start` and the program's sections may stay.
/// No spec clause (layout of the products).
#[test]
fn init_no_library_text_precedes_the_hot_group() {
    let dir = std::env::temp_dir().join(format!("niji-text-prefix-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let map = link_map(&dir, &root().join("target/niji/niji-crt1.o"));
    let _ = std::fs::remove_dir_all(&dir);
    let inputs = text_inputs(&map);
    let group = inputs.iter().position(|s| s.0.starts_with(".text.sorted.h")).expect("no .text.sorted.h* input section: hot group missing");
    let ahead: Vec<String> = inputs[..group].iter().filter(|s| s.2 > 0 && s.3.contains("libc.a(")).map(|s| format!("{} ({} bytes)", s.0, s.2)).collect();
    eprintln!("TEXT-PREFIX: hot group at {:#x}; {} input sections ahead of it", inputs[group].1, group);
    assert!(ahead.is_empty(), "TEXT-PREFIX: {} libc.a input sections lie ahead of the hot group (rename them in xtask/src/hottext.rs): {ahead:?}", ahead.len());
}

/// LAYOUT-WINDOW-BINS slice 2 (D-X.103; replaces LAYOUT-TEXT-PIN's CLUSTER-WINDOW): BIN-WINDOW. Every
/// window bin a counted `page_faults` mode touches, after the head bin, starts on a 64 KiB boundary of
/// the linked probe and lies inside one window, so a mode's text windows are those of its bins. Prints
/// the padding ahead of each bin (the alignment's cost). No spec clause (layout of the products).
#[test]
fn init_window_bins_start_on_window_boundaries() {
    let dir = std::env::temp_dir().join(format!("niji-bin-window-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let map = link_map(&dir, &root().join("target/niji/niji-crt1.o"));
    let file = std::fs::metadata(dir.join("page_faults")).map(|m| m.len()).unwrap_or(0);
    let _ = std::fs::remove_dir_all(&dir);
    let inputs = text_inputs(&map);
    eprintln!("PADDING: probe file {file} bytes; .text starts at {:#x}", inputs.first().map_or(0, |s| s.1));
    for (b, lo, hi) in bin_ranges(&map) {
        let prev = inputs.iter().filter(|s| s.2 > 0 && s.1 < lo).map(|s| s.1 + s.2).max().unwrap_or(lo);
        eprintln!("bin {b}: {lo:#x}..{hi:#x} ({} bytes; {} bytes of padding ahead of it)", hi.saturating_sub(lo), lo.saturating_sub(prev));
    }
    let bad = bin_window_errors(&map);
    assert!(bad.is_empty(), "{bad:#?}");
}

/// `niji-crt1.o` merged (`ld -r`) with `pad` bytes in `.text.unlikely.*` (`pre`: ahead of the hot
/// group) or in `.text` (`cold`: after it). The start file is the first object of the link, so the
/// pad shifts everything after it, as unrelated code of a program or the library would.
fn padded_crt1(dir: &Path, region: &str, pad: u64) -> PathBuf {
    padded_start(dir, region, pad, &root().join("target/niji/niji-crt1.o"))
}

/// [`padded_crt1`] for the start file `start`; region `data` puts the pad in `.data` (it moves the
/// end of `.data` against the start alignment of `.data1`).
fn padded_start(dir: &Path, region: &str, pad: u64, start: &Path) -> PathBuf {
    let body = match region {
        "data" => format!(".section .data.niji_pad,\"aw\",@progbits\n.fill {pad},1,0\n"),
        "pre" => format!(".section .text.unlikely.niji_pad,\"ax\",@progbits\n.fill {pad},1,0xcc\n"),
        // Shifts every `.lbss` object by `pad` against the page grid, as another emission order would.
        "lbss" => format!(".section .lbss.niji_pad,\"aw\",@nobits\n.zero {pad}\n"),
        // A program's own relro inputs, which the linker takes ahead of the library's start-up relro cluster.
        "relro" => format!(".section .data.rel.ro.local.niji_pad,\"aw\",@progbits\n.fill {pad},1,0\n"),
        // Relro the linker takes behind the start-up cluster (the second `.data.rel.ro` pattern of the default
        // script), as a story growing the library's other relro data would.
        "relro-tail" => format!(".section .data.rel.ro.niji_pad,\"aw\",@progbits\n.fill {pad},1,0\n"),
        _ => format!(".text\n.fill {pad},1,0xcc\n"),
    };
    let (s, o, crt1) = (dir.join("pad.s"), dir.join("pad.o"), dir.join("crt1pad.o"));
    std::fs::write(&s, body).expect("pad.s");
    assert!(Command::new("cc").arg("-c").arg(&s).arg("-o").arg(&o).status().expect("cc -c").success(), "pad.s does not assemble");
    let st = Command::new("ld").arg("-r").arg("-o").arg(&crt1).arg(start).arg(&o).status().expect("ld -r");
    assert!(st.success(), "ld -r of the padded start file failed");
    crt1
}

/// LAYOUT-TEXT-PIN (D-X.63): the 0-fault calls stay at 0 whatever code lies ahead of or after the
/// hot group. The probe linked with a start file padded by 0x800, 0x2000, 0x8000 and 0xF000 bytes,
/// ahead of the group (`pre`) and after it (`cold`): the first mktime after localtime_r, the first
/// string calls after printf and a same-directory rebind take no fault, and every cluster stays in
/// one 64 KiB window. Before the cluster alignment, the `pre` pads 0x800-0x3000 gave mktime 1
/// (LAYOUT-STABILITY-RETHINK). No spec clause (layout of the products).
#[test]
fn init_zero_fault_calls_hold_at_every_text_phase() {
    let base = std::env::temp_dir().join(format!("niji-text-phase-{}", std::process::id()));
    let mut bad = Vec::new();
    for region in ["pre", "cold"] {
        for pad in [0x800_u64, 0x2000, 0x8000, 0xF000] {
            let dir = base.join(format!("{region}-{pad:x}"));
            std::fs::create_dir_all(&dir).expect("temp dir");
            let crt1 = padded_crt1(&dir, region, pad);
            let map = link_map(&dir, &crt1);
            for e in bin_window_errors(&map) {
                bad.push(format!("{region} {pad:#x}: {e}"));
            }
            let exe = dir.join("page_faults");
            for mode in ["mktime", "strings", "rebind"] {
                let n = faults(&exe, mode);
                eprintln!("text phase {region} {pad:#x}: {mode} {n}");
                if n != 0 {
                    bad.push(format!("{region} {pad:#x}: {mode} {n} faults, want 0"));
                }
            }
        }
    }
    let _ = std::fs::remove_dir_all(&base);
    assert!(bad.is_empty(), "text phase: {bad:#?}");
}

/// LAYOUT-STARTUP-RODATA (D-X.62; no spec clause, layout of the products): the read-only data start-up
/// reads is grouped in `.rodata1`, which starts on a 64 KiB boundary (the start object's empty
/// `.rodata1`), so it occupies one 64 KiB fault-around window wherever `.rodata` ends. Before the
/// grouping, `page_faults.c` linked with 4 KiB steps of extra text read its start-up constants from
/// 2 to 4 windows (fast) and 4 to 6 (release). Each of 16 links here adds `0x30 + k * 4 KiB` bytes
/// of text, covering every 4 KiB position of `.rodata` in a window.
#[test]
fn init_startup_rodata_stays_in_one_window_for_any_text_size() {
    let dir = std::env::temp_dir().join(format!("niji-startup-ro-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let mut spans = Vec::new();
    for k in 0..16u64 {
        let pad = 0x30 + k * 4096;
        let (src, obj, exe) = (dir.join(format!("pad{k}.s")), dir.join(format!("pad{k}.o")), dir.join(format!("pf{k}")));
        std::fs::write(&src, format!("\t.text\n\t.globl niji_test_pad{k}\nniji_test_pad{k}:\n\t.skip {pad}, 0x90\n\t.section .note.GNU-stack,\"\",@progbits\n")).expect("pad source");
        assert!(Command::new("cc").arg("-c").arg(&src).arg("-o").arg(&obj).status().expect("cc").success(), "pad object");
        build_with(&exe, &[obj.to_str().expect("utf-8 path")]);
        let out = Command::new("readelf").arg("-SW").arg(&exe).output().expect("readelf");
        let text = String::from_utf8_lossy(&out.stdout);
        let line = text.lines().find(|l| l.split_once(']').and_then(|(_, r)| r.split_whitespace().next()) == Some(".rodata1")).unwrap_or_else(|| panic!("pad {pad:#x}: no .rodata1 in the probe"));
        let f: Vec<&str> = line.split(']').nth(1).expect("section line").split_whitespace().collect();
        let (start, size) = (u64::from_str_radix(f[2], 16).expect("address"), u64::from_str_radix(f[4], 16).expect("size"));
        spans.push((pad, start, size));
    }
    let _ = std::fs::remove_dir_all(&dir);
    for (pad, start, size) in &spans {
        eprintln!("text pad {pad:#x}: .rodata1 {start:#x}+{size:#x}");
    }
    for (pad, start, size) in &spans {
        assert!(*size > 0, "pad {pad:#x}: .rodata1 is empty (start-up read-only data not grouped?)");
        assert_eq!(start >> 16, (start + size - 1) >> 16, "pad {pad:#x}: .rodata1 {start:#x}+{size:#x} straddles a 64 KiB window boundary");
    }
    // The cause, when every span above happened to fit: the start alignment the grouping relies on.
    for (pad, start, _) in &spans {
        assert_eq!(start % 65536, 0, "pad {pad:#x}: .rodata1 at {start:#x} is not 64 KiB aligned (entry.S's .rodata1 not first?)");
    }
}

/// A Rust symbol without its crate hashes (`Cs<hash>_` -> `C`) or split / ThinLTO suffixes: the form of
/// the keys in the build's traced `startup-data.keys`.
fn unhashed_key(name: &str) -> String {
    let name = symbol_stem(name.rsplit_once(".llvm.").map_or(name, |(s, _)| s));
    let (mut out, mut rest) = (String::new(), name);
    while let Some(at) = rest.find("Cs") {
        let (head, tail) = rest.split_at(at);
        out.push_str(head);
        let after = tail.strip_prefix("Cs").unwrap_or(tail);
        match after.split_once('_') {
            Some((h, r)) if !h.is_empty() && h.bytes().all(|c| c.is_ascii_alphanumeric()) && r.starts_with(|c: char| c.is_ascii_digit()) => {
                out.push('C');
                rest = r;
            }
            _ => {
                out.push_str("Cs");
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// LAYOUT-DATA-CLUSTERS (D-X.64): every written start-up object the page-fault trace found (kind `rw`
/// in the build's traced `startup-data.keys`) that is a `.data`/`.bss` static of at most 4 KiB sits in
/// the `.data1` cluster of libc.a, so start-up writes the fewest pages wherever the rest of `.data`
/// and `.bss` puts it. One left in `.data`/`.bss` is named. No spec clause (layout of the products).
#[test]
fn init_written_startup_objects_are_in_the_data1_cluster() {
    let keys: std::collections::BTreeSet<String> = std::fs::read_to_string(generated_list("startup-data.keys"))
        .expect("startup-data.keys")
        .lines()
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            (f.len() == 3 && f[1] == "rw").then(|| symbol_stem(f[0]).to_string())
        })
        .collect();
    let out = Command::new("objdump").arg("-t").arg(root().join("target/niji/libc.a")).output().expect("objdump");
    let table = String::from_utf8_lossy(&out.stdout).into_owned();
    let (mut moved, mut named, mut bad) = (0, 0, Vec::new());
    for l in table.lines() {
        // `<value> <flags> <section>\t<size> [.hidden ]<name>`
        let Some((a, b)) = l.split_once('\t') else { continue };
        let (Some(section), Some(size), Some(name)) = (a.split_whitespace().last(), b.split_whitespace().next().and_then(|z| u64::from_str_radix(z, 16).ok()), b.split_whitespace().last()) else { continue };
        // The split archive's alias names an object the loop counts by its own name (D-X.242).
        if name.starts_with("__niji_split.") {
            continue;
        }
        // Only a static in a section of its own (`.data.<symbol>`) can be moved by name; a C object in a
        // section named otherwise (`__environ` in `.bss.environ`) is out of scope (D-X.64, open).
        if section == ".data1" && (name.ends_with("4heap4HEAP") || ["environ", "niji_machine_fold_limit", "niji_machine_cmp_sse_null", "niji_machine_set_mid"].contains(&name)) {
            named += 1;
        }
        if !keys.contains(&unhashed_key(name)) || (section != ".data1" && !section.contains(name)) {
            continue;
        }
        if section == ".data1" {
            moved += 1;
        } else if ((section.starts_with(".data.") && !section.starts_with(".data.rel.ro")) || section.starts_with(".bss.") || section.starts_with(".lbss.")) && size <= 4096 {
            bad.push(format!("{name} ({size} bytes) in {section}"));
        }
    }
    eprintln!("written start-up objects in .data1: {moved}");
    assert!(moved > 0, "no written start-up key is in .data1 (move_startup_state not applied?)");
    // LAYOUT-DATA-CLUSTERS-2: heap::HEAP (over 4 KiB, named in STATE_KEY_SUFFIXES) and C's environ
    // (by section name) are written by every start and join the cluster too, as do fold.S's start-up words.
    assert_eq!(named, 5, "heap::HEAP, environ and fold.S start-up words not all in .data1 (STATE_KEY_SUFFIXES / STATE_C_SECTIONS / fold.S)");
    assert!(bad.is_empty(), "written start-up objects outside the .data1 cluster (xtask/src/coldbss.rs move_startup_state): {bad:#?}");
}

/// (address, size) of section `name` in `exe` (`readelf -SW`).
fn section_span(exe: &Path, name: &str) -> Option<(u64, u64)> {
    let out = Command::new("readelf").arg("-SW").arg(exe).output().expect("readelf");
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    let line = text.lines().find(|l| l.split_once(']').and_then(|(_, r)| r.split_whitespace().next()) == Some(name))?;
    let f: Vec<&str> = line.split(']').nth(1)?.split_whitespace().collect();
    Some((u64::from_str_radix(f[2], 16).ok()?, u64::from_str_radix(f[4], 16).ok()?))
}

/// The `page_faults` modes [`init_data_clusters_hold_at_every_text_phase`] counts at every `lbss` and `data` pad.
const PHASE_MODES: [&str; 5] = ["true", "tool", "fork", "forkmt", "forkmt-parent"];

/// The bound row and the name of a fork mode of [`PHASE_MODES`]; `None` for the start-up modes.
fn fork_bound_of(mode: &str) -> Option<(&'static str, &'static str)> {
    match mode {
        "fork" => Some(("FORK_BOUND", "fork child")),
        "forkmt" => Some(("FORK_MT_BOUND", "fork child with threads")),
        "forkmt-parent" => Some(("FORK_MT_PARENT_BOUND", "fork parent with threads")),
        _ => None,
    }
}

/// LAYOUT-DATA-CLUSTERS (D-X.64): the start-up data clusters hold whatever code lies ahead of or after
/// the hot group. The probe linked with a start file padded by 0x800, 0x2000, 0x8000 and 0xF000 bytes
/// (`pre`, `cold`, as the text-phase test) and with `.lbss` shifted by 0x800 and 0x2000 bytes (`lbss`, as
/// another emission order of the large tables would): `.rodata1` sits in one 64 KiB window, `.data1` (the
/// written start-up state, heap::HEAP and environ included: LAYOUT-DATA-CLUSTERS-2) takes exactly
/// ceil(size / 4 KiB) pages, and the start-up, tool and fork-child fault counts are the same at every
/// `cold`, `lbss` and `data` pad, the fork child within its `FORK_BOUND` row. Before the clusters, the `cold` pads moved the
/// read-only data window by one (LAYOUT-STABILITY-RETHINK). LAYOUT-DATA-CLUSTERS-5 (#4602): `data` pads
/// `.data` by 0x800, 0x1000, 0x2000 and 0x3000 bytes ahead of every library object, as another order of
/// `.data` would (a libm change re-partitioned niji_boundary's codegen units and moved
/// `__libc_single_threaded` and `_IO_2_1_stdout_` to a page of their own): start-up writes nothing in
/// `.data` outside the cluster, so the counts stay. The text pads' cause check (GATE-HONEST-METRICS, #8133: no
/// start-up function outside the hot group) is one test per traced mode, [`traced_startup_text_in_the_hot_group`]
/// (HOT-TEXT-TRACE-SPLIT-2, D-X.221). The `forkmt` modes fork with a second thread alive, so `fork` takes and
/// releases the library's locks on both sides: their bounds hold the child's and the parent's copy-on-write pages
/// (the `startup(fork)` group, crates/kernel/src/phase.rs, D-X.235). No spec clause (layout of the products).
#[test]
fn init_data_clusters_hold_at_every_text_phase() {
    let base = std::env::temp_dir().join(format!("niji-data-phase-{}", std::process::id()));
    let (mut bad, mut counts) = (Vec::new(), std::collections::BTreeMap::new());
    for region in ["pre", "cold", "lbss", "data"] {
        let pads: &[u64] = match region {
            "lbss" => &[0x800, 0x2000],
            "data" => &[0x800, 0x1000, 0x2000, 0x3000],
            _ => &[0x800, 0x2000, 0x8000, 0xF000],
        };
        for &pad in pads {
            let dir = base.join(format!("{region}-{pad:x}"));
            std::fs::create_dir_all(&dir).expect("temp dir");
            let crt1 = padded_crt1(&dir, region, pad);
            let _map = link_map(&dir, &crt1);
            let exe = dir.join("page_faults");
            match section_span(&exe, ".rodata1") {
                Some((a, z)) if z > 0 && a >> 16 == (a + z - 1) >> 16 => {}
                other => bad.push(format!("{region} {pad:#x}: .rodata1 {other:x?} not in one 64 KiB window")),
            }
            match section_span(&exe, ".data1") {
                Some((a, z)) if z > 0 && ((a + z - 1) >> 12) - (a >> 12) + 1 == z.div_ceil(4096) => eprintln!("data phase {region} {pad:#x}: .data1 {a:#x}+{z:#x}"),
                other => bad.push(format!("{region} {pad:#x}: .data1 {other:x?} takes more than ceil(size / 4 KiB) pages")),
            }
            // GATE-HONEST-METRICS (#8133): the text pads (`pre`, `cold`) no longer compare fault counts. A count
            // there moved by one when unrelated bytes made a start-up function outside the hot group straddle a
            // 64 KiB window (the per-locale-directory load on a host without locale-archive), and passed again
            // when other bytes moved it back. The cause is checked instead, at every phase at once, one test per
            // traced mode ([`startup_text_outside_the_hot_group`] below). Equal counts stay required at the `lbss` and `data`
            // pads, which move the `.lbss` and `.data` objects against the page grid (the written start-up state
            // must not be there) and no text.
            for mode in PHASE_MODES.into_iter().filter(|_| region == "lbss" || region == "data") {
                let n = faults(&exe, mode);
                eprintln!("data phase {region} {pad:#x}: {mode} {n}");
                counts.entry(mode).or_insert_with(Vec::new).push((format!("{region} {pad:#x}"), n));
            }
        }
    }
    let _ = std::fs::remove_dir_all(&base);
    for (mode, seen) in &counts {
        if seen.iter().any(|(_, n)| *n != seen[0].1) {
            bad.push(format!("{mode}: fault count moves with the data phase: {seen:?}"));
        }
        let Some((key, what)) = fork_bound_of(mode) else { continue };
        let bound = bound_value(key);
        let most = seen.iter().map(|(_, n)| *n).max().unwrap_or(0);
        report_bound(key, &format!("{what} at every data phase, most page faults"), most, bound, &format!("over {} phases", seen.len()));
        if most > bound {
            bad.push(format!("{what} above its bound {key} {bound}: {seen:?}"));
        }
    }
    assert!(bad.is_empty(), "data phase: {bad:#?}");
}

/// The `page_faults` modes whose start-up text [`startup_text_outside_the_hot_group`] traces: the whole-process
/// probes of [`init_data_clusters_hold_at_every_text_phase`] (`fork` traced into its child) and `locale`. Each is
/// a test of its own (`init_<mode>_startup_text_is_in_the_hot_group`, HOT-TEXT-TRACE-SPLIT-2, D-X.221), so nextest
/// runs the four traces in parallel; [`traced_startup_text_in_the_hot_group`] refuses a mode not listed here.
const TRACED_STARTUP_MODES: [&str; 4] = ["true", "locale", "tool", "fork"];

/// The probe linked unpadded (one link checks every text phase: group membership is by section) in a directory
/// of this test's own, its start-up text traced in `mode` of [`TRACED_STARTUP_MODES`]: fails naming every
/// function of `libc.a` it ran outside the hot group.
fn traced_startup_text_in_the_hot_group(mode: &str) {
    assert!(TRACED_STARTUP_MODES.contains(&mode), "{mode} is not a traced start-up mode");
    let dir = std::env::temp_dir().join(format!("niji-traced-{mode}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let map = link_map(&dir, &root().join("target/niji/niji-crt1.o"));
    let outside = startup_text_outside_the_hot_group(&dir.join("page_faults"), &map, mode);
    let _ = std::fs::remove_dir_all(&dir);
    assert!(outside.is_empty(), "traced start-up text, mode {mode}: {outside:#?}");
}

/// LAYOUT-DATA-CLUSTERS (D-X.64), GATE-HONEST-METRICS (D-X.165, #8133), mode `true` with the host's own files:
/// no libc.a function start-up runs lies outside the hot group. No spec clause (layout of the products).
#[test]
fn init_true_startup_text_is_in_the_hot_group() {
    traced_startup_text_in_the_hot_group("true");
}

/// LAYOUT-DATA-CLUSTERS (D-X.64), GATE-HONEST-METRICS (D-X.165, #8133), mode `locale` with the build's
/// locale-archive (#8323): no libc.a function it runs lies outside the hot group. No spec clause (layout of the
/// products).
#[test]
fn init_locale_startup_text_is_in_the_hot_group() {
    traced_startup_text_in_the_hot_group("locale");
}

/// LAYOUT-DATA-CLUSTERS (D-X.64), GATE-HONEST-METRICS (D-X.165, #8133), mode `tool` with the build's
/// locale-archive (#8323): no libc.a function it runs lies outside the hot group. No spec clause (layout of the
/// products).
#[test]
fn init_tool_startup_text_is_in_the_hot_group() {
    traced_startup_text_in_the_hot_group("tool");
}

/// LAYOUT-DATA-CLUSTERS (D-X.64), GATE-HONEST-METRICS (D-X.165, #8133), mode `fork` traced into its child, with
/// the host's own files: no libc.a function it runs lies outside the hot group. No spec clause (layout of the
/// products).
#[test]
fn init_fork_startup_text_is_in_the_hot_group() {
    traced_startup_text_in_the_hot_group("fork");
}

/// The build traces `page_faults fork` once per CPU class into its fork child (tools/hottext/regen.sh). Every class
/// run, not only the first, must run the program as configured (its arguments, environment and cwd) and follow its
/// child: two virtual classes any x86-64 host executes, each run's line in the tracer's report file
/// (`HOT_TEXT_REPORT`) must show a followed fork.
/// `forkmt` forks with a second thread alive: traced twice, the two lists must be byte-identical (the layout orders
/// by them; a trace that let both threads run gave a different order nearly every time, D-27.118).
/// No spec clause (layout of the products).
#[test]
fn init_fork_trace_follows_the_child_in_every_class_run() {
    let dir = std::env::temp_dir().join(format!("niji-traced-fork-classes-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let _ = link_map(&dir, &root().join("target/niji/niji-crt1.o"));
    let classes = ["base-erms", "base"];
    let mut lists = Vec::new();
    for (i, mode) in ["fork", "forkmt", "forkmt"].into_iter().enumerate() {
        let (out, report) = (dir.join(format!("names.{i}")), dir.join(format!("report.{i}")));
        let o = Command::new("gdb")
            .args(["-nx", "-batch", "-x"])
            .arg(root().join("tools/hottext/trace_gdb.py"))
            .arg("--args")
            .arg(dir.join("page_faults"))
            .arg(mode)
            .env("HOT_TEXT_OUT", &out)
            .env("HOT_TEXT_REPORT", &report)
            .env("HOT_TEXT_CLASSES", classes.join(","))
            .env("HOT_TEXT_ENV_LANG", "en_US.UTF-8")
            .env("HOT_TEXT_STDIN", "/dev/null")
            .env("HOT_TEXT_FOLLOW_FORK", "child")
            .env("PYTHONDONTWRITEBYTECODE", "1")
            .stdin(Stdio::null())
            .output()
            .expect("gdb (the build's tracer needs it too)");
        // The tracer's lines are read from its report file, never from stderr: the detached fork parent writes its
        // fault line there in two writes while the trace goes on, and the tracer's line can land between them.
        let err = String::from_utf8_lossy(&o.stderr);
        let lines = std::fs::read_to_string(&report).unwrap_or_default();
        let followed: Vec<(&str, u32)> = lines
            .lines()
            .filter_map(|l| l.strip_prefix("trace_gdb: class ")?.split_once(": "))
            .filter_map(|(c, rest)| Some((c, rest.split_once(" fork(s) followed")?.0.parse().ok()?)))
            .collect();
        let tail = err.lines().rev().take(4).collect::<Vec<_>>().join(" | ");
        assert!(o.status.success(), "trace of page_faults {mode} over classes {classes:?} failed ({}): {tail}", o.status);
        for c in classes {
            assert!(followed.iter().any(|&(k, n)| k == c && n > 0), "{mode}, class {c}: its run followed no fork child ({followed:?}): {tail}");
        }
        lists.push(std::fs::read_to_string(&out).expect("the tracer's list"));
    }
    let _ = std::fs::remove_dir_all(&dir);
    if lists[1] != lists[2] {
        let (a, b): (Vec<&str>, Vec<&str>) = (lists[1].lines().collect(), lists[2].lines().collect());
        let at = a.iter().zip(&b).position(|(x, y)| x != y).unwrap_or(a.len().min(b.len()));
        panic!(
            "two traces of page_faults forkmt differ from line {} ({:?} vs {:?}): the list follows thread timing",
            at + 1,
            a.get(at),
            b.get(at)
        );
    }
}

/// GATE-HONEST-METRICS (#8133, owner ruling: gate on the cause, not on count equality across pads). Every
/// function of `libc.a` that `exe` (the probe linked with map text `map`) runs in `mode` (one of
/// [`TRACED_STARTUP_MODES`]) lies inside the hot group's address range ([`hot_text_range`]); one line per function outside it, naming
/// the function and its input section. Traced with the build's tracer (`tools/hottext/trace_gdb.py`, a
/// one-shot int3 byte on every function) on the host's own CPU, with the environment the fault probes run
/// with (`LANG=en_US.UTF-8`, stdin `/dev/null`). One locale load form is checked, the locale-archive (the CI
/// host's default, and the form the build traces): `true` and `fork`, which load no locale, run with the host's
/// own data files (no redirection); `locale` and `tool` run with the build's data files in their archive form
/// (`canon_host.sh`'s redirection), whatever form the host's own files take (GATE-HONEST-METRICS-4, owner
/// ruling #8323: grouping the per-locale-directory load path is held until it is measured). Where a function lies does
/// not depend on any pad: group membership is by section, so one link checks every text phase, and a
/// function outside the group is named whether or not a pad happens to make it straddle a window (the count
/// equality it replaces saw it only then). No spec clause (layout of the products).
fn startup_text_outside_the_hot_group(exe: &Path, map: &str, mode: &str) -> Vec<String> {
    let (lo, hi) = hot_text_range(map);
    assert!(lo < hi, "no .text.startup / .text.sorted.h* input sections in the link map");
    let inputs = text_inputs(map);
    let dir = exe.parent().expect("probe directory");
    let tracer = root().join("tools/hottext/trace_gdb.py");
    // GATE-HONEST-METRICS-4 (#8323): the locale load form is pinned to the archive. The host's own files run
    // whichever form the host has (a host without locale-archive reads one directory per locale), so the modes
    // that load a locale take the build's data files (`canon_host.sh`): its archive redirection (last line).
    // The modes that load no locale take the host's files and need no redirection, so they skip `canon_host.sh`.
    let (form, redirect) = match mode {
        "locale" | "tool" => {
            let canon = dir.join("canon");
            let o = Command::new("bash").arg(root().join("tools/hottext/canon_host.sh")).arg(&canon).stdin(Stdio::null()).output().expect("bash");
            assert!(o.status.success(), "canon_host.sh failed ({}): {}", o.status, String::from_utf8_lossy(&o.stderr).trim());
            let archive = String::from_utf8_lossy(&o.stdout).lines().next_back().unwrap_or_default().to_string();
            assert!(archive.contains("/usr/lib/locale/locale-archive="), "canon_host.sh archive redirection: {archive:?}");
            ("build files, locale-archive", archive)
        }
        _ => ("host files", String::new()),
    };
    let (names, addrs, log) = (dir.join(format!("names.{mode}")), dir.join(format!("addrs.{mode}")), dir.join(format!("gdb.{mode}.log")));
    let o = Command::new("gdb")
        .args(["-nx", "-batch", "-x"])
        .arg(&tracer)
        .arg("--args")
        .arg(exe)
        .arg(mode)
        .env("HOT_TEXT_OUT", &names)
        .env("HOT_TEXT_ADDRS", &addrs)
        .env("HOT_TEXT_CLASSES", "host")
        .env("HOT_TEXT_ENV_LANG", "en_US.UTF-8")
        .env("HOT_TEXT_STDIN", "/dev/null")
        .env("HOT_TEXT_FOLLOW_FORK", if mode == "fork" { "child" } else { "" })
        .env("HOT_TEXT_REDIRECT", &redirect)
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .stdin(Stdio::null())
        .output()
        .expect("gdb (the build's tracer needs it too)");
    let _ = std::fs::write(&log, &o.stderr);
    let text = std::fs::read_to_string(&addrs).unwrap_or_default();
    assert!(
        o.status.success() && !text.is_empty(),
        "trace of page_faults {mode} ({form}) failed ({}): {}",
        o.status,
        String::from_utf8_lossy(&o.stderr).lines().rev().take(6).collect::<Vec<_>>().join(" | ")
    );
    let ran: std::collections::BTreeSet<u64> = text.lines().filter_map(|l| u64::from_str_radix(l.trim(), 16).ok()).collect();
    let syms = Command::new("nm").arg("--defined-only").arg(exe).output().expect("nm");
    let mut names: std::collections::BTreeMap<u64, Vec<String>> = std::collections::BTreeMap::new();
    for l in String::from_utf8_lossy(&syms.stdout).lines() {
        if let [a, _, n] = l.split_whitespace().collect::<Vec<_>>()[..]
            && let Ok(a) = u64::from_str_radix(a, 16) {
                names.entry(a).or_default().push(n.to_string());
            }
    }
    let (mut outside, mut library) = (Vec::new(), 0usize);
    for &a in &ran {
        let Some(s) = inputs.iter().find(|s| s.2 > 0 && (s.1..s.1.saturating_add(s.2)).contains(&a)) else { continue };
        if !s.3.contains("libc.a(") {
            continue; // the program's own functions and the start file's `_start` (`.text.startup`)
        }
        library = library.saturating_add(1);
        if !(lo..hi).contains(&a) {
            outside.push(format!("{mode} ({form}): {} at {a:#x} ({}, {}) runs outside the hot group {lo:#x}..{hi:#x}", names.get(&a).map_or("?".into(), |n| n.join("/")), s.0, s.3));
        }
    }
    eprintln!("traced start-up text: {} functions ran ({library} of libc.a) in mode {mode} ({form}); {} outside the hot group {lo:#x}..{hi:#x}", ran.len(), outside.len());
    outside
}

/// The input sections of a link map whose name starts with `prefix`: (name, address, size). GNU ld prints a
/// long name on a line of its own and the address and size on the next.
fn map_inputs(map: &str, prefix: &str) -> Vec<(String, u64, u64)> {
    let lines: Vec<&str> = map.lines().collect();
    let hex = |s: &str| s.strip_prefix("0x").and_then(|h| u64::from_str_radix(h, 16).ok());
    let mut out = Vec::new();
    for (i, l) in lines.iter().enumerate() {
        let mut f = l.split_whitespace();
        let Some(name) = f.next().filter(|n| l.starts_with(' ') && n.starts_with(prefix)) else { continue };
        let mut rest: Vec<&str> = f.collect();
        if rest.is_empty() {
            rest = lines.get(i.saturating_add(1)).map(|n| n.split_whitespace().collect()).unwrap_or_default();
        }
        if let (Some(a), Some(s)) = (rest.first().and_then(|a| hex(a)), rest.get(1).and_then(|s| hex(s))) {
            out.push((name.to_string(), a, s));
        }
    }
    out
}

/// The bytes of `*fill*` (alignment padding) a link map shows inside the output section `name`, from its
/// header line (the name at column 0) to the next output section's.
fn output_fill(map: &str, name: &str) -> u64 {
    let mut inside = false;
    let mut fill: u64 = 0;
    for l in map.lines() {
        if !l.starts_with(' ') && l.starts_with('.') {
            inside = l.split_whitespace().next() == Some(name);
            continue;
        }
        let mut f = l.split_whitespace();
        if inside && f.next() == Some("*fill*") {
            let size = f.nth(1).and_then(|s| s.strip_prefix("0x")).and_then(|h| u64::from_str_radix(h, 16).ok()).unwrap_or(0);
            fill = fill.saturating_add(size);
        }
    }
    fill
}

/// STARTUP-DATA-PAGE-ALIGN (pending record STARTUP-DATA-PAGE-ALIGN-1, series D-X): the written start-up data takes
/// the same pages whatever lies ahead of it. The probe linked with a start file padded by 0x4d0, 0x800, 0xc18 and
/// 0x14d0 bytes of `.data.rel.ro.local` (`relro`: a program's own relro inputs, which the linker takes first, as an
/// unrelated change ahead of the cluster would; LIBM-F32-BESSEL-LARGE-6 moved the start-up relro objects by 0x4d0
/// bytes and two pages) and of `.lbss` (`lbss`): the start-up relro cluster (`.data.rel.ro.local.niji_startup*`,
/// xtask/src/startup_ro.rs) starts on a page boundary and spans the same number of pages at every pad and unpadded,
/// and `heap::RESERVE_MEM` and `global_locale::SLOTS` start on a page boundary (their heads are the start-up part).
/// No spec clause (layout of the products).
#[test]
fn init_startup_data_pages_hold_at_every_data_phase() {
    let base = std::env::temp_dir().join(format!("niji-startup-pages-{}", std::process::id()));
    let (mut bad, mut spans) = (Vec::new(), Vec::new());
    for (region, pad) in [("none", 0_u64), ("relro", 0x4d0), ("relro", 0x800), ("relro", 0xc18), ("relro", 0x14d0), ("lbss", 0x4d0), ("lbss", 0xc18)] {
        let dir = base.join(format!("{region}-{pad:x}"));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let crt1 = if pad == 0 { root().join("target/niji/niji-crt1.o") } else { padded_crt1(&dir, region, pad) };
        let map = link_map(&dir, &crt1);
        let cluster = map_inputs(&map, ".data.rel.ro.local.niji_startup");
        let (lo, hi) = cluster.iter().filter(|c| c.2 > 0).fold((u64::MAX, 0), |(lo, hi), c| (lo.min(c.1), hi.max(c.1.saturating_add(c.2))));
        if lo >= hi {
            bad.push(format!("{region} {pad:#x}: no start-up relro cluster in the link"));
            continue;
        }
        let pages = (hi.saturating_sub(1) >> 12).saturating_sub(lo >> 12).saturating_add(1);
        eprintln!("startup pages {region} {pad:#x}: relro cluster {lo:#x}..{hi:#x}, {pages} pages, {} sections", cluster.len());
        if lo & 0xfff != 0 {
            bad.push(format!("{region} {pad:#x}: relro cluster starts at {lo:#x}, not on a page boundary"));
        }
        spans.push((format!("{region} {pad:#x}"), pages));
        // STARTUP-DATA-PAGE-ALIGN-2: the start file's 64 KiB relro alignment comes ahead of the cluster, so relro
        // holds no more fill than the cluster head's own alignment (behind the cluster it padded the rest of relro
        // by 56 KiB, into a second fault-around window: first %.2f 3 -> 4 faults, coreutils-shaped 50 -> 51).
        let fill = output_fill(&map, ".data.rel.ro");
        if fill >= 4096 {
            bad.push(format!("{region} {pad:#x}: .data.rel.ro holds {fill:#x} bytes of fill, a page or more"));
        }
        // The written start-up objects of a page or more: RESERVE_MEM, and (STARTUP-DATA-PAGE-ALIGN-3) the locale
        // table global_locale::SLOTS, whose first records start-up writes. BSS-BY-FIRST-USE (D-X.249): SLOTS is a
        // first-call entry of startup-state.list, so it is in a bare `.lbss` input of its split member; the map's
        // symbol line (the `__niji_split.` alias) gives its address.
        let lbss = map_inputs(&map, ".lbss");
        let symbol_at = |suffix: &str| {
            map.lines().find_map(|l| match l.split_whitespace().collect::<Vec<_>>().as_slice() {
                [a, n] if n.ends_with(suffix) => a.strip_prefix("0x").and_then(|h| u64::from_str_radix(h, 16).ok()),
                _ => None,
            })
        };
        for (suffix, what) in [("4heap11RESERVE_MEM", "heap::RESERVE_MEM"), ("13global_locale5SLOTS", "global_locale::SLOTS")] {
            let mut found: Vec<(String, u64)> = lbss.iter().filter(|s| s.0.ends_with(suffix)).map(|s| (s.0.clone(), s.1)).collect();
            if found.is_empty()
                && let Some(a) = symbol_at(suffix).filter(|a| lbss.iter().any(|s| s.0 == ".lbss" && s.1 <= *a && *a < s.1.saturating_add(s.2)))
            {
                found.push((what.to_string(), a));
            }
            if found.is_empty() {
                bad.push(format!("{region} {pad:#x}: {what} not found in .lbss"));
            }
            for (name, a) in found {
                if a & 0xfff != 0 {
                    bad.push(format!("{region} {pad:#x}: {name} at {a:#x}, not on a page boundary"));
                }
            }
        }
    }
    let _ = std::fs::remove_dir_all(&base);
    if spans.iter().any(|(_, n)| *n != spans[0].1) {
        bad.push(format!("the start-up relro cluster's page count moves with the data phase: {spans:?}"));
    }
    assert!(bad.is_empty(), "startup data pages: {bad:#?}");
}

/// LAYOUT-GOT-ORDER (D-X.140): a static program linked against `libc.a` has no `.got`, whatever the size of
/// `.data.rel.ro` (GNU ld's default script puts `.got` right behind it, so its page used to move with that size mod
/// 4096: LAYOUT-BYTE-BUDGETS-3 step 3). `cargo xtask so` marks the library's GOT-indirect add/cmp operands
/// relaxable, and the link turns them into immediates. The probe is linked unpadded and with 64, 512 and 4000 bytes
/// of relro behind the start-up cluster (`relro-tail`); the cluster's page count does not move either.
/// No spec clause (layout of the products).
#[test]
fn init_static_probe_has_no_got_at_any_relro_size() {
    let base = std::env::temp_dir().join(format!("niji-no-got-{}", std::process::id()));
    let (mut bad, mut spans) = (Vec::new(), Vec::new());
    for pad in [0_u64, 64, 512, 4000] {
        let dir = base.join(format!("relro-tail-{pad}"));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let crt1 = if pad == 0 { root().join("target/niji/niji-crt1.o") } else { padded_crt1(&dir, "relro-tail", pad) };
        let map = link_map(&dir, &crt1);
        let got: Vec<(String, u64, u64)> = map_inputs(&map, ".got").into_iter().filter(|g| g.0 == ".got" && g.2 > 0).collect();
        eprintln!("relro-tail {pad}: .got inputs {got:x?}");
        if !got.is_empty() {
            bad.push(format!("relro-tail {pad}: the static probe has a .got ({got:x?}): a GOT-indirect operand of libc.a was not relaxed (D-X.140)"));
        }
        let cluster = map_inputs(&map, ".data.rel.ro.local.niji_startup");
        let (lo, hi) = cluster.iter().filter(|c| c.2 > 0).fold((u64::MAX, 0), |(lo, hi), c| (lo.min(c.1), hi.max(c.1.saturating_add(c.2))));
        spans.push((pad, (hi.saturating_sub(1) >> 12).saturating_sub(lo >> 12).saturating_add(1)));
    }
    let _ = std::fs::remove_dir_all(&base);
    if spans.iter().any(|(_, n)| *n != spans[0].1) {
        bad.push(format!("the start-up relro cluster's page count moves with the relro behind it: {spans:?}"));
    }
    assert!(bad.is_empty(), "static probe GOT: {bad:#?}");
}

/// The default linker script (`ld --verbose`) with every input section of `.data`, `.bss` and `.lbss` on
/// a 64 KiB boundary of its own (`SUBALIGN`), so each object there that a run touches faults at its own
/// address; `.data1` stays packed. tools/hottext/startup_data.sh traces the same way (it aligns `.data1` too).
fn isolated_data_script(dir: &Path) -> PathBuf {
    let out = Command::new("ld").arg("--verbose").output().expect("ld --verbose");
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    let (mut inside, mut script, mut n) = (false, String::new(), 0_u32);
    for l in text.lines() {
        if l.starts_with("=====") {
            inside = !inside;
            continue;
        }
        if !inside {
            continue;
        }
        let t = l.trim_start();
        let isolated = [".data", ".bss", ".lbss"].iter().any(|s| t.strip_prefix(*s).is_some_and(|r| r.starts_with(char::is_whitespace) && r.trim_start().starts_with(':')));
        match l.split_once(':') {
            Some((a, b)) if isolated => {
                script.push_str(&format!("{a}: SUBALIGN(65536){b}\n"));
                n = n.saturating_add(1_u32);
            }
            _ => {
                script.push_str(l);
                script.push('\n');
            }
        }
    }
    assert!(n >= 3, "ld --verbose: the .data/.bss/.lbss output sections were not found ({n})");
    let path = dir.join("isolated.ld");
    std::fs::write(&path, script).expect("isolated.ld");
    path
}

/// LAYOUT-DATA-CLUSTERS-5 (#4602, D-X.69): the writable data start-up touches is keyed by access
/// (the build's traced `startup-data.keys`) and joins `.data1`; a key the trace no longer matches (a static
/// renamed, or split by another codegen-unit partition) is named here instead of costing a page that
/// moves with unrelated changes. The probe is linked with every `.data`, `.bss` and `.lbss` input
/// section on a 64 KiB boundary of its own and `true` is traced with `perf record -e page-faults -d`:
/// a fault in a static of at most 4 KiB in a section of its own outside `.data1` (what
/// `xtask/src/coldbss.rs` moves by key) is named. LAYOUT-STARTUP-STATE-TIME (#4901): `localtime_mktime`
/// (setenv, the first localtime_r and the first mktime) is traced the same way, so a first-call static
/// left undeclared is named here, not found later as a fault that moved with emission order.
/// LAYOUT-SINGLE-FAULT-TEST (#4869): the check is by object, so a single fault the count bounds keep as
/// slack is named too (dropping `_nl_msg_cat_cntr` from the list cost the `locale` probe one fault, inside
/// LOCALE_BOUND). Every object the list can declare is in scope (up to its `STATE_DECLARED_MAX` row, heap::HEAP's
/// 5376 bytes included), and a fault in a library member's shared `.data`/`.bss` (a C or assembly object
/// without a section of its own) is named by the symbol it hit; [`STARTUP_PROBE_MODES`] must list every
/// mode of `page_faults.c` but [`THREADED_PROBE_MODES`]. Accepted places: `.data1`, and for first calls the `.lbss` cluster (D-X.74).
/// No spec clause (layout of the products).
#[test]
fn init_startup_data_accesses_are_in_the_data1_cluster() {
    let declared_max = bound_value("STATE_DECLARED_MAX");
    // Every probe mode is traced: a mode added to page_faults.c without a trace here would leave its
    // first-call statics unchecked. (`true` is the probe's default, selected by no `strcmp`.)
    let source = std::fs::read_to_string(root().join("crates/core/tests/oracle/page_faults.c")).expect("page_faults.c");
    let modes: std::collections::BTreeSet<&str> = source.split("strcmp(argv[1], \"").skip(1).filter_map(|s| s.split_once('"').map(|(m, _)| m)).filter(|m| *m != "relay").collect();
    let untraced: Vec<&&str> = modes.iter().filter(|m| !STARTUP_PROBE_MODES.contains(m) && !THREADED_PROBE_MODES.contains(m)).collect();
    assert!(modes.len() >= 3 && untraced.is_empty(), "STARTUP-DATA-KEYS: page_faults.c modes {untraced:?} are in neither STARTUP_PROBE_MODES nor THREADED_PROBE_MODES (found {modes:?})");
    let dir = std::env::temp_dir().join(format!("niji-startup-access-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let script = isolated_data_script(&dir);
    let (exe, map, data) = (dir.join("page_faults"), dir.join("page_faults.map"), dir.join("perf.data"));
    let (t, m) = (format!("-Wl,-T,{}", script.display()), format!("-Wl,-Map={}", map.display()));
    build_crt1(&exe, &[&t, &m], &root().join("target/niji/niji-crt1.o"));
    let map = std::fs::read_to_string(&map).expect("link map");
    let inputs: Vec<(String, u64, u64, String)> = [".data", ".bss", ".lbss"]
        .into_iter()
        .filter(|o| map.lines().any(|l| !l.starts_with(' ') && l.split_whitespace().next() == Some(*o)))
        .flat_map(|o| output_inputs(&map, o))
        .collect();
    // (address, size, name) of every sized object of the probe, to name the object a fault hit.
    let nm = Command::new("nm").args(["-nS", "--defined-only"]).arg(&exe).output().expect("nm");
    let objects: Vec<(u64, u64, String)> = String::from_utf8_lossy(&nm.stdout)
        .lines()
        .filter_map(|l| match l.split_whitespace().collect::<Vec<_>>().as_slice() {
            [a, s, _, n] => Some((u64::from_str_radix(a, 16).ok()?, u64::from_str_radix(s, 16).ok()?, (*n).to_string())),
            _ => None,
        })
        .collect();
    // LAYOUT-STARTUP-STATE-TIME (#4901): `localtime_mktime` runs start-up, setenv("TZ"), the first
    // localtime_r (zone load) and the first mktime; a static those first calls touch outside `.data1`
    // sits on a `.bss` page whose place follows emission order, and its fault moved into the first
    // localtime_r with unrelated code growth (time_compat::GENERATION, process::TABLE_ON
    // and ENV_OWNED). Each mode's trace is checked the same way. LAYOUT-STARTUP-STATE-LOCALE (#4915):
    // every start-up probe mode, so setlocale's statics (the `locale` and `tool` probes read 50/51 and
    // 54/55/56 by `.bss` pad) and those of the other first calls are named too.
    let (mut touched, mut bad) = (std::collections::BTreeSet::new(), std::collections::BTreeSet::new());
    for mode in STARTUP_PROBE_MODES {
        let rec = Command::new("perf")
            .args(["record", "-q", "-e", "page-faults", "-c", "1", "-d", "-o"])
            .arg(&data)
            .arg("--")
            .arg(&exe)
            .arg(mode)
            .current_dir("/")
            .env_clear()
            .env("LANG", "en_US.UTF-8")
            .stdout(Stdio::null())
            .output();
        let rec = match rec {
            Ok(r) => r,
            Err(e) => {
                let _ = std::fs::remove_dir_all(&dir);
                eprintln!("SKIP init_startup_data_accesses_are_in_the_data1_cluster: perf cannot be run ({e}); the fault data addresses need perf");
                return;
            }
        };
        let err = String::from_utf8_lossy(&rec.stderr).into_owned();
        if !rec.status.success() && (err.contains("perf_event_paranoid") || err.contains("Permission denied")) {
            let _ = std::fs::remove_dir_all(&dir);
            eprintln!("SKIP init_startup_data_accesses_are_in_the_data1_cluster: page-fault events are not permitted here: {}", err.trim());
            return;
        }
        assert!(rec.status.success(), "perf record of `page_faults {mode}` failed: {}", err.trim());
        let script_out = Command::new("perf").args(["script", "-F", "addr", "-i"]).arg(&data).output().expect("perf script");
        let addrs: Vec<u64> = String::from_utf8_lossy(&script_out.stdout).split_whitespace().filter_map(|w| u64::from_str_radix(w, 16).ok()).collect();
        assert!(!addrs.is_empty(), "perf recorded no page fault of `page_faults {mode}`");
        for a in addrs {
            let Some((name, start, size, file)) = inputs.iter().find(|s| s.1 <= a && a < s.1 + s.2) else { continue };
            touched.insert(format!("{mode}: {name} ({size} bytes, {file})"));
            // The probe's own objects (`strings` writes its `.data.rel`) are not the library's to declare.
            if !(file.contains("libc.a(") || file.ends_with("niji-crt1.o")) {
                continue;
            }
            // A static in a section of its own is declared by name (D-X.64), up to the list's size limit.
            let own = (name.starts_with(".data.") && !name.starts_with(".data.rel.ro")) || name.starts_with(".bss.") || name.starts_with(".lbss.");
            if own && *size <= declared_max {
                bad.insert(format!("{mode}: {name} ({size} bytes, {file}) outside .data1"));
            }
            // A member's shared section (`.data`, `.bss`, `.data.rel.local` of a C or assembly object): the
            // object the fault hit, which needs a section of its own before the list can declare it.
            if !own && name != ".lbss" {
                let object = objects.iter().find(|o| o.0 <= a && a < o.0 + o.1.max(1) && o.0 >= *start && o.0 < start + size);
                match object {
                    Some((_, osize, oname)) if *osize <= declared_max => {
                        bad.insert(format!("{mode}: {oname} ({osize} bytes) in shared {name} of {file} outside .data1 (give it a section of its own)"));
                    }
                    Some(_) => {}
                    None => {
                        bad.insert(format!("{mode}: {name}+{:#x} of {file} (no symbol) outside .data1", a - start));
                    }
                }
            }
            // LAYOUT-STARTUP-STATE-LOCALE-3 (ruling #4942): the first-call cluster (`.lbss` itself; the cold
            // tables are `.lbss.<symbol>`) holds no state `true` touches, or every process pays its page.
            if mode == "true" && name == ".lbss" && file.contains("libc.a(") {
                bad.insert(format!("true: first-call cluster {name} ({size} bytes, {file}): every-process state declared `first_use`"));
            }
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
    eprintln!("start-up accesses in .data/.bss/.lbss outside .data1: {touched:#?}");
    assert!(bad.is_empty(), "STARTUP-DATA-KEYS: start-up touches statics outside the .data1 cluster (declare each with niji_kernel::phase!, crates/kernel/src/phase.rs): {bad:#?}");
}

/// LAYOUT-STARTUP-STATE-LOCALE (ruling #4923): within each library object, the start-up state in `.data1`
/// is linked in phase order (`xtask/src/coldbss.rs::state_order`, its report `startup-state.tsv`),
/// not in the order the compiler emitted it: that order changed with any code change elsewhere, and the
/// `.data1` pages then held other objects (the tool probe read 54 on next and 55 at 9 pads on a branch
/// that only added libm code). The probe's map gives each `.data1` input section and its object; every
/// declared static found there (by symbol, as the list names it) must follow the list within its
/// object. No spec clause (layout of the products).
#[test]
fn init_startup_state_follows_the_declared_order() {
    let dir = std::env::temp_dir().join(format!("niji-state-order-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let map = link_map(&dir, &root().join("target/niji/niji-crt1.o"));
    let nm = Command::new("nm").args(["-n", "--defined-only"]).arg(dir.join("page_faults")).output().expect("nm");
    let _ = std::fs::remove_dir_all(&dir);
    // LAYOUT-STARTUP-STATE-LOCALE-3 (ruling #4942): and the first-call cluster (`.lbss` inputs named `.lbss`
    // itself), in list order within each cluster, starting a page.
    let first_call: Vec<(String, u64, u64, String)> = output_inputs(&map, ".lbss").into_iter().filter(|s| s.0 == ".lbss" && s.2 > 0).collect();
    let lead = first_call.iter().find(|s| s.3.contains("libc.a(")).expect("no first-call cluster (.lbss) from libc.a in the link map");
    assert_eq!(lead.1 % 4096, 0, "STATE-ORDER: the first-call cluster starts at {:#x}, not on a page (FIRST_CALL_ALIGN)", lead.1);
    let inputs: Vec<(String, u64, u64, String)> = output_inputs(&map, ".data1").into_iter().chain(first_call).collect();
    // The build's placement report (`xtask so`: member, section, new name, in link order): a phase section
    // names the object's path (`<crate>::<module>::<NAME>`, matched by its v0 tail) or a C name.
    let report = std::fs::read_to_string(generated_list("startup-state.tsv")).expect("startup-state.tsv");
    let entries: Vec<String> = report.lines().filter_map(|l| l.split('\t').nth(1)).map(|s| s.split_once(".niji.phase.").map_or(s, |(_, t)| t).to_string()).collect();
    let position = |sym: &str| -> Option<usize> {
        let stem = symbol_stem(sym);
        entries.iter().position(|e| {
            // After the tag: `start.<rank><group>.`, `use.<rank><call>.` or `so.<call>.` (D-X.243).
            let path = e.splitn(3, '.').nth(2).unwrap_or(e.as_str());
            let path = if path.contains("::") { path } else { path.rsplit('.').next().unwrap_or(path) };
            if path.contains("::") { stem.ends_with(&path.split("::").map(|s| format!("{}{s}", s.len())).collect::<String>()) } else { stem == path }
        })
    };
    let (mut last, mut seen, mut bad) = (std::collections::BTreeMap::<String, (usize, String)>::new(), 0_usize, Vec::new());
    for l in String::from_utf8_lossy(&nm.stdout).lines() {
        let w: Vec<&str> = l.split_whitespace().collect();
        let (Some(a), Some(name)) = (w.first().and_then(|a| u64::from_str_radix(a, 16).ok()), w.get(2)) else { continue };
        let Some((cluster, _, _, file)) = inputs.iter().find(|s| s.1 <= a && a < s.1 + s.2.max(1)) else { continue };
        let file = &format!("{cluster} {file}");
        let Some(p) = position(name) else { continue };
        seen = seen.saturating_add(1);
        if let Some((q, prev)) = last.get(file).filter(|(q, _)| *q > p) {
            bad.push(format!("{file}: {name} (entry {p}) after {prev} (entry {q})"));
        }
        let keep = last.get(file).is_none_or(|(q, _)| *q <= p);
        if keep {
            last.insert(file.clone(), (p, (*name).to_string()));
        }
    }
    assert!(seen.saturating_mul(2) >= entries.len(), "only {seen} declared statics found in .data1 of {} entries (symbols renamed?)", entries.len());
    assert!(bad.is_empty(), "STATE-ORDER: .data1 is not in phase order (startup-state.tsv): {bad:#?}");
}

/// LAYOUT-DATA-CLUSTERS-4 (D-X.68, D-27.10): every static PIE starts whatever the phase of its data.
/// The static-PIE start relocates an executable with exactly one writable `PT_LOAD`, and the linker
/// starts a new segment where the gap before a writable section reaches a page; a 16 KiB `.data1`
/// start left a 3-page gap after `.data`, and the start refused the program (exit 127). A program
/// with initialised TLS, a constructor and relro pointers (`.tdata` and `.init_array` ahead of
/// `.data.rel.ro`), linked through `niji-rcrt1.o` with `.data` padded to each 4 KiB phase of a
/// 16 KiB boundary, must have one writable `PT_LOAD` and run to exit 0. No spec clause (layout of
/// the start object).
#[test]
fn init_static_pie_keeps_one_writable_segment_at_every_data_phase() {
    let base = std::env::temp_dir().join(format!("niji-spie-phase-{}", std::process::id()));
    std::fs::create_dir_all(&base).expect("temp dir");
    let src = base.join("spie.c");
    let prog = "static int ctor_ran;\n__attribute__((constructor)) static void mark(void) { ctor_ran = 1; }\n\
                __thread int tls_seed = 7;\nstatic const char *const names[] = { \"zero\", \"one\" };\n\
                const char *const *volatile names_ref = names;\n\
                int main(void) { return ctor_ran == 1 && tls_seed == 7 && names_ref[1][1] == 'n' ? 0 : 3; }\n";
    std::fs::write(&src, prog).expect("spie.c");
    let rcrt1 = root().join("target/niji/niji-rcrt1.o");
    let mut bad = Vec::new();
    for pad in [0_u64, 0x800, 0x1000, 0x2000, 0x3000] {
        let dir = base.join(format!("data-{pad:x}"));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let start = if pad == 0 { rcrt1.clone() } else { padded_start(&dir, "data", pad, &rcrt1) };
        let exe = dir.join("spie");
        let st = Command::new("cc")
            .args(["-std=gnu17", "-O1", "-nostdlib", "-fno-builtin", "-static-pie", "-fPIE", "-Wl,-z,pack-relative-relocs"])
            .arg(&start)
            .arg(&src)
            .arg(root().join("target/niji/libc.a"))
            .args(["-lgcc", "-o"])
            .arg(&exe)
            .status()
            .expect("cc");
        assert!(st.success(), "data {pad:#x}: the static PIE does not link against the products");
        let ph = Command::new("readelf").arg("-lW").arg(&exe).output().expect("readelf -l");
        let text = String::from_utf8_lossy(&ph.stdout);
        let writable = text.lines().filter(|l| l.split_whitespace().next() == Some("LOAD") && l.split_whitespace().nth(6).is_some_and(|f| f.contains('W'))).count();
        if writable != 1 {
            bad.push(format!("data {pad:#x}: {writable} writable PT_LOAD segments (the static-PIE start relocates one)"));
        }
        let run = Command::new(&exe).stdin(Stdio::null()).output().expect("run the static PIE");
        if run.status.code() != Some(0) {
            bad.push(format!("data {pad:#x}: static PIE exit status {:?}: {}", run.status.code(), String::from_utf8_lossy(&run.stderr).trim()));
        }
    }
    let _ = std::fs::remove_dir_all(&base);
    assert!(bad.is_empty(), "static PIE data phase: {bad:#?}");
}
