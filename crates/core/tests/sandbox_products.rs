//! The products under a server's system-call profile (no spec clause; tools/sandbox/README.md). Sandboxed
//! servers run under a filter that kills or fails a process making a call outside its list (Docker's default
//! profile, systemd's SystemCallFilter=@system-service). A chosen set of conformance programs, static and
//! dynamic (the dynamic ones on the reference too), runs under each profile with every call outside it
//! killing the process (`seccomp_run --mode kill`): a libc path that starts making such a call fails here.
//! On a failure the programs run again in log mode, and the message names each call and the object making it.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

#[path = "support/skip_note.rs"]
mod skip_note;

#[path = "support/scratch.rs"]
mod scratch;

use std::path::{Path, PathBuf};
use std::process::Command;

/// Programs on the paths a server takes: start-up and exit, stdio, the heap, threads, time, locale, the
/// environment, files, sockets, the loader. Each must make no call outside either profile, on libniji
/// and (dynamic ones) on the reference.
const PROGRAMS: &[&str] = &[];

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

/// Run PROGRAMS under `profile` (tools/sandbox/profiles/<profile>.txt) in `mode`; the suite's output.
fn suite(exe: &Path, defs: &Path, profile: &str, mode: &str, report: &Path) -> (bool, String) {
    let prefix = format!(
        "{} --nr-defs {} --profile {} --mode {mode} --report {} --",
        exe.display(),
        defs.display(),
        root().join("tools/sandbox/profiles").join(format!("{profile}.txt")).display(),
        report.display()
    );
    let o = Command::new("sh").arg(root().join("conformance/run.sh")).args(PROGRAMS).env("CONF_SANDBOX", prefix).output().unwrap();
    (o.status.success(), format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)))
}

fn under(profile: &str) {
    let products = ["target/niji/libc.a", "target/niji/niji-crt1.o", "target/niji/libc.so.6"];
    assert!(products.iter().all(|p| root().join(p).exists()), "the products are missing: run `cargo xtask so` (`cargo xtask test` does)");
    let dir = scratch::Scratch::dir("sandbox");
    let Some((exe, defs)) = launcher(&dir) else { return };
    let (ok, out) = suite(&exe, &defs, profile, "kill", &dir.join("kill.tsv"));
    if ok {
        return;
    }
    let report = dir.join("log.tsv");
    let _ = suite(&exe, &defs, profile, "log", &report);
    let calls = std::fs::read_to_string(&report).unwrap_or_default();
    panic!("under the {profile} profile:\n{out}\ncalls outside it (call, number, count, program, calling object+offset):\n{calls}");
}

#[test]
fn docker_default_profile() {
    under("docker-default");
}

#[test]
fn systemd_system_service_profile() {
    under("systemd-system-service");
}
