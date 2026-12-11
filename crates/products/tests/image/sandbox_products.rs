//! The products under a server's system-call profile (no spec clause; tools/sandbox/README.md). Sandboxed
//! servers run under a filter that kills or fails a process making a call outside its list (Docker's default
//! profile, systemd's SystemCallFilter=@system-service). A chosen set of conformance programs, static and
//! dynamic (the dynamic ones on the reference too), runs under each profile with every call outside it
//! killing the process (`seccomp_run --mode kill`), except the known ones a `<profile>.expected` file lists,
//! which get the profile's own answer so their fallbacks run: a libc path that starts making a new call fails here.
//! On a failure the programs run again in log mode, and the message names each call and the object making it.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

#[path = "../../../core/tests/support/skip_note.rs"]
mod skip_note;

#[path = "../../../core/tests/support/scratch.rs"]
mod scratch;

use std::path::{Path, PathBuf};
use std::process::Command;

/// Programs on the paths a server takes: start-up and exit, stdio, the heap, threads, time, locale, the
/// environment, files, sockets, the loader. Each must make no call outside either profile, on libniji
/// and (dynamic ones) on the reference; none runs under a set-ID or namespace wrapper (RUN-SECURE,
/// RUN-WRAP), which no_new_privs or the profiles refuse.
const PROGRAMS: &[&str] = &[
    "s01_startup", "s01_env", "s01_exit_threads", "s00_threads", "s03_rlimit_as", "s07_setlocale_first_case",
    "s12_printf", "s12_stdio_mt_front", "s13_readdir_alone", "s15_accept_seccomp", "s18_fork", "s18_spawn_vm",
    "s20_pthread_kill", "s22_lifecycle", "s22_cancel", "s22_stack_bounds", "s23_zones", "s24_hostname_chk",
    // dynamic: the loader, dlopen, a thread under the program's own filter, the self-bound stdio
    "s27_dlopen_failures", "s27_dlerror_threads", "s22_stack_sandbox", "s22_stack_bounds_dyn", "x_self_bind_stdio",
];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The launcher and the host's call numbers, built once per test process; None (reported) when no C
/// compiler or no seccomp.
fn launcher(dir: &Path) -> Option<(PathBuf, PathBuf)> {
    if skip_note::missing("cc") {
        skip_note::skipped("skipped: sandbox products: no C compiler");
        return None;
    }
    let status = std::fs::read_to_string("/proc/self/status").unwrap();
    if !status.lines().any(|l| l.starts_with("Seccomp:")) {
        skip_note::skipped("skipped: sandbox products: the kernel has no seccomp");
        return None;
    }
    let exe = dir.join("seccomp_run");
    let defs = dir.join("nr.defs");
    let o = Command::new("cc").args(["-O1", "-o"]).arg(&exe).arg(root().join("tools/sandbox/seccomp_run.c")).output().unwrap();
    assert!(o.status.success(), "seccomp_run.c does not build: {}", String::from_utf8_lossy(&o.stderr));
    let o = Command::new("cc").args(["-dM", "-E", "-include", "asm/unistd.h", "-x", "c", "/dev/null"]).output().unwrap();
    assert!(o.status.success(), "the kernel's call numbers: {}", String::from_utf8_lossy(&o.stderr));
    std::fs::write(&defs, &o.stdout).unwrap();
    Some((exe, defs))
}

/// Run `programs` under `profile` (tools/sandbox/profiles/<profile>.txt) in `mode`; the suite's output.
/// `known`: with the profile's known calls outside it (`<profile>.expected`), if any.
fn suite(exe: &Path, defs: &Path, profile: &str, known: bool, programs: &[&str], mode: &str, report: &Path) -> (bool, String) {
    let dir = root().join("tools/sandbox/profiles");
    let expected = [dir.join(format!("{profile}.expected"))];
    let files: Vec<String> = [dir.join(format!("{profile}.txt"))]
        .iter()
        .chain(expected.iter().filter(|_| known))
        .filter(|f| f.exists())
        .map(|f| format!("--profile {}", f.display()))
        .collect();
    let prefix = format!("{} --nr-defs {} {} --mode {mode} --report {} --", exe.display(), defs.display(), files.join(" "), report.display());
    let o = Command::new("sh").arg(root().join("conformance/run.sh")).args(programs).env("CONF_SANDBOX", prefix).output().unwrap();
    (o.status.success(), format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)))
}

fn under(profile: &str, known: bool, programs: &[&str]) {
    let products = ["target/niji/libc.a", "target/niji/niji-crt1.o", "target/niji/libc.so.6"];
    assert!(products.iter().all(|p| root().join(p).exists()), "the products are missing: run `cargo xtask so` (`cargo xtask test` does)");
    let dir = scratch::Scratch::dir("sandbox");
    let Some((exe, defs)) = launcher(&dir) else { return };
    let (ok, out) = suite(&exe, &defs, profile, known, programs, "kill", &dir.join("kill.tsv"));
    if ok {
        return;
    }
    let report = dir.join("log.tsv");
    let _ = suite(&exe, &defs, profile, known, programs, "log", &report);
    let log = std::fs::read_to_string(&report).unwrap_or_default();
    let calls: String = log.lines().filter(|l| l.starts_with("outside")).map(|l| format!("{l}\n")).collect();
    // The known calls seen, by name: a failure with no new call is one of their fallbacks.
    let mut known: Vec<&str> = log.lines().filter_map(|l| l.strip_prefix("expected\t")?.split('\t').next()).collect();
    known.sort_unstable();
    known.dedup();
    panic!("under the {profile} profile:\n{out}\ncalls outside it (call, number, count, program, calling object+offset):\n{calls}expected calls seen (given the profile's own answer): {}", known.join(" "));
}

/// D-X.240; `no spec clause`: Docker's default profile, the expected calls given EPERM.
#[test]
fn docker_default_profile() {
    under("docker-default", true, PROGRAMS);
}

/// D-3.35; `no spec clause`: a program that takes no heap slow path makes no call outside Docker's
/// profile, its known ones included: the heap's node question is not asked at start-up.
#[test]
fn docker_default_profile_start_makes_no_known_call() {
    under("docker-default", false, &["s01_startup"]);
}

/// D-X.240; `no spec clause`: systemd's @system-service set.
#[test]
fn systemd_system_service_profile() {
    under("systemd-system-service", true, PROGRAMS);
}
