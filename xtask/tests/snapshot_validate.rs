//! SNAPSHOT-VALIDATE-SCRIPT: the snapshot validation driver (`tools/snapshot/validate.py`) and its data
//! (`tools/snapshot/steps.toml`, `tools/snapshot/allowed.toml`) are checked by its Python suite,
//! `tools/snapshot/test_validate.py`: one test per harness defect of the hand-run snapshots (kit copies that lost
//! links and `logs-*` inputs, evidence in RAM, NODATA passing as rc 0, waiting subshells, a bash script under sh,
//! label lists a substitution missed) and the judging (rules, masks, rows, recorded and new differences, the verdict
//! line). This test runs that suite, so a change to the tool or its data is gated like code.
//!
//! Trace: no spec clause (release tooling).

use std::path::PathBuf;
use std::process::Command;

/// The snapshot driver and data files the Python suite exercises (named here so `cargo xtask affected` selects
/// this test when one changes).
const SNAPSHOT_FILES: [&str; 6] = [
    "tools/snapshot/validate.py",
    "tools/snapshot/steps.toml",
    "tools/snapshot/allowed.toml",
    "tools/snapshot/agent/relay.sh",
    "tools/snapshot/agent/cdiff-gather.sh",
    "tools/snapshot/test_validate.py",
];

#[test]
fn snapshot_validate_suite_passes() {
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
    for f in SNAPSHOT_FILES {
        assert!(repo.join(f).is_file(), "{f} is missing");
    }
    let suite = repo.join("tools/snapshot/test_validate.py");
    let out = Command::new("python3").arg("-I").arg(&suite).current_dir(&repo).output().expect("run python3 on tools/snapshot/test_validate.py");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "tools/snapshot/test_validate.py failed:\n{stderr}");
    let ran = stderr.lines().find_map(|l| l.strip_prefix("Ran ").and_then(|r| r.split(' ').next()).and_then(|n| n.parse::<u32>().ok()));
    assert!(ran.is_some_and(|n| n >= 20), "the suite ran {ran:?} tests (at least 20 expected):\n{stderr}");
}

// CDIFF-RERUN-ON-SIGNAL: the configure diff the cdiff step runs (`handoff/configure-diff/`) reruns a differing package
// once when a conftest behind its difference ended by a signal, keeps a row only if the rerun still differs, and keeps
// the differing packages' probe tars. Its suite `handoff/configure-diff/test_rerun.py` proves that on a recorded
// config.log pair. Trace: no spec clause (release tooling).
/// The tool files the suite exercises (named here so `cargo xtask affected` selects this test when one changes).
const TOOL: [&str; 9] = [
    "handoff/configure-diff/after.sh",
    "handoff/configure-diff/diff.py",
    "handoff/configure-diff/extract.py",
    "handoff/configure-diff/signals.py",
    "handoff/configure-diff/test_rerun.py",
    "handoff/configure-diff/testdata/getcwd.stock.config.log",
    "handoff/configure-diff/testdata/getcwd.killed.config.log",
    "handoff/configure-diff/testdata/real.stock.config.log",
    "handoff/configure-diff/testdata/real.niji.config.log",
];

#[test]
fn configure_diff_rerun_suite_passes() {
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
    for f in TOOL {
        assert!(repo.join(f).is_file(), "{f} is missing");
    }
    let suite = repo.join("handoff/configure-diff/test_rerun.py");
    let out = Command::new("python3").arg("-I").arg(&suite).current_dir(&repo).output().expect("run python3 on test_rerun.py");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "handoff/configure-diff/test_rerun.py failed:\n{stderr}");
    let ran = stderr.lines().find_map(|l| l.strip_prefix("Ran ").and_then(|r| r.split(' ').next()).and_then(|n| n.parse::<u32>().ok()));
    assert!(ran.is_some_and(|n| n >= 5), "the suite ran {ran:?} tests (5 expected):\n{stderr}");
}

// COUNT-ENV-LENGTH: the snapshot kit's start-up counter (`tools/snapshot/kit/execcount.c`) counts a program with the
// same argv[0] and AT_EXECFN wherever the program lies (normalised), and its pair form refuses LD_LIBRARY_PATH values
// or PT_INTERP paths of unequal length (refused: the loader's work grows with both, and no padding removes it).
// Trace: no spec clause (release tooling).
/// The counter's source (named here so `cargo xtask affected` selects this test when it changes).
const EXECCOUNT: &str = "tools/snapshot/kit/execcount.c";

/// A program without a C library whose user-mode instruction count grows with every byte of argv[0], of AT_EXECFN
/// and of the environment (byte loops at -O0), so an input the counter lets through shows in its count.
const WALK_C: &str = r#"
static unsigned long walk(const char *s) { unsigned long n = 0; while (s && s[n]) n++; return n; }
void cmain(long *sp) {
    long argc = sp[0];
    char **argv = (char **)(sp + 1), **e = argv + argc + 1;
    unsigned long n = 0;
    for (long i = 0; i < argc; i++) n += walk(argv[i]);
    for (; *e; e++) n += walk(*e);
    for (unsigned long *auxv = (unsigned long *)(e + 1); auxv[0]; auxv += 2)
        if (auxv[0] == 31) n += walk((const char *)auxv[1]);
    __asm__ volatile("syscall" : : "a"(231L), "D"((long)(n & 0)));
    for (;;) {}
}
__asm__(".globl _start\n_start:\n\tmov %rsp, %rdi\n\tand $-16, %rsp\n\tcall cmain\n\thlt\n");
"#;

fn instr_min(line: &str) -> u64 {
    let w: Vec<&str> = line.split_whitespace().collect();
    let i = w.iter().position(|x| *x == "instr_min").unwrap_or_else(|| panic!("no instr_min in {line:?}"));
    w[i + 1].parse().unwrap_or_else(|_| panic!("instr_min in {line:?}"))
}

#[test]
fn execcount_normalises_or_refuses() {
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("execcount");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("make the test directory");
    let cc = |args: &[&std::ffi::OsStr]| {
        let out = Command::new("cc").args(args).output().expect("run cc");
        assert!(out.status.success(), "cc {args:?} failed:\n{}", String::from_utf8_lossy(&out.stderr));
    };
    let ec = dir.join("execcount");
    cc(&["-O2".as_ref(), "-o".as_ref(), ec.as_os_str(), repo.join(EXECCOUNT).as_os_str()]);
    let walk = dir.join("walk");
    std::fs::write(dir.join("walk.c"), WALK_C).expect("write walk.c");
    let walk_c = dir.join("walk.c");
    let flags = ["-O0", "-static", "-nostdlib", "-fno-stack-protector", "-fcf-protection=none", "-o"];
    let args: Vec<&std::ffi::OsStr> = flags.iter().map(|f| f.as_ref()).chain([walk.as_os_str(), walk_c.as_os_str()]).collect();
    cc(&args);
    // The same program at a path 24 bytes longer.
    let long = dir.join("walk-under-a-longer-name");
    std::os::unix::fs::symlink(&walk, &long).expect("symlink the program");
    let run = |args: &[&std::ffi::OsStr]| {
        let out = Command::new(&ec).args(args).output().expect("run execcount");
        (out.status.code(), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
    };

    // Refused before anything runs: LD_LIBRARY_PATH values of unequal length.
    let (code, _, err) = run(&["--pair".as_ref(), "3".as_ref(), "/a".as_ref(), walk.as_os_str(), "/ab".as_ref(), walk.as_os_str()]);
    assert_eq!(code, Some(6), "an unequal LD_LIBRARY_PATH pair was not refused: {err}");
    assert!(err.contains("LD_LIBRARY_PATH lengths differ (2 and 3 bytes)"), "{err}");
    // Refused: PT_INTERP paths of unequal length (two dynamic programs, never run).
    std::fs::write(dir.join("m.c"), "int main(void) { return 0; }\n").expect("write m.c");
    let m_c = dir.join("m.c");
    let (d1, d2) = (dir.join("d1"), dir.join("d2"));
    for (out, interp) in [(&d1, "/lib64/ld-linux-x86-64.so.2"), (&d2, "/lib64/./ld-linux-x86-64.so.2")] {
        let link = format!("-Wl,--dynamic-linker={interp}");
        cc(&["-o".as_ref(), out.as_os_str(), m_c.as_os_str(), link.as_ref()]);
    }
    let (code, _, err) = run(&["--pair".as_ref(), "3".as_ref(), "/a".as_ref(), d1.as_os_str(), "/b".as_ref(), d2.as_os_str()]);
    assert_eq!(code, Some(6), "an unequal PT_INTERP pair was not refused: {err}");
    assert!(err.contains("PT_INTERP lengths differ (27 and 29 bytes)"), "{err}");

    // Normalised: the program's path does not reach it (argv[0], AT_EXECFN), so both paths count alike. The minimum
    // of 51 runs: the counter adds +0 to +2 to some runs of a program this short, never less than its count.
    let (code, short_out, err) = run(&["/a".as_ref(), "51".as_ref(), walk.as_os_str()]);
    if code == Some(4) {
        eprintln!("execcount_normalises_or_refuses: counting part skipped, no user-mode instruction counter here: {err}");
        return;
    }
    assert_eq!(code, Some(0), "execcount failed: {err}");
    let (code, long_out, err) = run(&["/a".as_ref(), "51".as_ref(), long.as_os_str()]);
    assert_eq!(code, Some(0), "execcount failed: {err}");
    for out in [&short_out, &long_out] {
        assert!(out.trim_end().ends_with("libpath_len 2 interp_len 0"), "{out}");
    }
    assert_eq!(instr_min(&short_out), instr_min(&long_out), "the program's path reached its count:\n{short_out}{long_out}");
    let (code, pair, err) = run(&["--pair".as_ref(), "51".as_ref(), "/a".as_ref(), walk.as_os_str(), "/b".as_ref(), long.as_os_str()]);
    assert_eq!(code, Some(0), "execcount --pair failed: {err}");
    let lines: Vec<&str> = pair.lines().collect();
    assert!(lines.len() == 2 && lines[0].starts_with("A ") && lines[1].starts_with("B "), "{pair}");
    assert_eq!(instr_min(lines[0]), instr_min(lines[1]), "the pair's counts differ:\n{pair}");
}

// SNAPSHOT-KIT-LOADER-PROOF: `execcount --loader LDSO` (and `--loader-a`/`--loader-b` of the pair form) proves, in
// one uncounted start before the counted runs, that LDSO is the interpreter the kernel starts the program with. A
// row pointed at another loader (a libniji row that would run the host's) is refused with exit 7 and nothing is
// counted; a proved row prints its usual stdout line, the verdict going to stderr only.
// Trace: no spec clause (release tooling).
#[test]
fn execcount_loader_proof_refuses_another_loader() {
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("execcount-loader");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("make the test directory");
    let cc = |args: &[&str]| {
        let out = Command::new("cc").args(args).output().expect("run cc");
        assert!(out.status.success(), "cc {args:?} failed:\n{}", String::from_utf8_lossy(&out.stderr));
    };
    let p = |n: &str| format!("{}", dir.join(n).display());
    let (ec, m_c, host) = (p("execcount"), p("m.c"), p("host"));
    cc(&["-O2", "-o", &ec, repo.join(EXECCOUNT).to_str().unwrap()]);
    std::fs::write(&m_c, "int main(void) { return 0; }\n").expect("write m.c");
    // A host program: its interpreter is the host's loader, the one a failed interpreter rewrite leaves in place.
    let host_ld = "/lib64/ld-linux-x86-64.so.2";
    cc(&["-o", &host, &m_c, "-Wl,--build-id", &format!("-Wl,--dynamic-linker={host_ld}")]);
    let run = |args: &[&str]| {
        let out = Command::new(&ec).args(args).output().expect("run execcount");
        (out.status.code(), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
    };
    // The loader the row expects: libniji's built ld.so when present, else another object with a build id (the
    // program itself), which no kernel maps as an interpreter.
    let niji = repo.join("target/niji/ld-linux-x86-64.so.2");
    let expected = if niji.is_file() { format!("{}", niji.display()) } else { host.clone() };
    eprintln!("execcount_loader_proof: the expected loader is {expected}");

    // Refused: the host program under the expected (libniji) loader, single form and either side of a pair.
    let (code, out, err) = run(&["--loader", &expected, "/a", "3", &host]);
    assert_eq!(code, Some(7), "a row run by the host's loader was not refused: {err}");
    assert!(err.contains(&format!("execcount: refused: {host} is started by the object at 0x")) && err.contains(&format!("not {expected} (build id ")) && err.contains("nothing counted"), "{err}");
    assert!(out.is_empty() && !err.contains("loader proved"), "a refused row printed counts: {out}");
    let (code, out, err) = run(&["--pair", "3", "--loader-b", &expected, "/a", &host, "/b", &host]);
    assert_eq!(code, Some(7), "the pair's side B run by the host's loader was not refused: {err}");
    assert!(out.is_empty(), "{out}");
    let (code, _, err) = run(&["--pair", "3", "--loader-a", &expected, "/a", &host, "/b", &host]);
    assert_eq!(code, Some(7), "the pair's side A run by the host's loader was not refused: {err}");
    // Refused: a static program (no interpreter), and an expected loader without a build id.
    let st = p("static");
    std::fs::write(dir.join("s.c"), "void _start(void) { __asm__ volatile(\"syscall\" : : \"a\"(231L), \"D\"(0L)); }\n").expect("write s.c");
    cc(&["-O2", "-static", "-nostdlib", "-fno-stack-protector", "-o", &st, &p("s.c")]);
    let (code, _, err) = run(&["--loader", host_ld, "/a", "3", &st]);
    assert_eq!(code, Some(7), "a static program was not refused: {err}");
    assert!(err.contains("has no program interpreter (AT_BASE 0)"), "{err}");
    let noid = p("noid");
    cc(&["-o", &noid, &m_c, "-Wl,--build-id=none"]);
    let (code, _, err) = run(&["--loader", &noid, "/a", "3", &host]);
    assert_eq!(code, Some(7), "an expected loader without a build id was not refused: {err}");
    assert!(err.contains("has no GNU build id"), "{err}");

    // Proved: the host program under the host's loader; the proof comes before the counted runs and leaves stdout
    // as it was (one line, the usual fields), whether or not this host has a user-mode instruction counter.
    let (code, out, err) = run(&["--loader", host_ld, "/a", "3", &host]);
    assert!(err.starts_with(&format!("execcount: loader proved: {host} is started by {host_ld} (build id ")), "{err}");
    if code == Some(4) {
        eprintln!("execcount_loader_proof: counting part skipped, no user-mode instruction counter here: {err}");
        return;
    }
    assert_eq!(code, Some(0), "a proved row failed: {err}");
    assert!(out.lines().count() == 1 && out.starts_with("instr_median ") && out.trim_end().ends_with(&format!("libpath_len 2 interp_len {}", host_ld.len())), "{out}");
    let (code, out, err) = run(&["--pair", "3", "--loader-a", host_ld, "--loader-b", host_ld, "/a", &host, "/b", &host]);
    assert_eq!(code, Some(0), "a proved pair failed: {err}");
    assert_eq!(err.matches("execcount: loader proved: ").count(), 2, "{err}");
    assert!(out.lines().count() == 2, "{out}");
}
