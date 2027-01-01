//! Binary-compatibility acceptance corpus: validates unmodified host glibc-linked utilities,
//! host-compiled `.symver`-pinned compat probes, `-no-pie` `R_X86_64_COPY` relocations against
//! `_res@GLIBC_2.2.5`, `LD_AUDIT` callbacks, and dynamic C++17 `libstdc++.so.6` threads and
//! exceptions under libniji's `ld-linux-x86-64.so.2`, `libc.so.6`, and `libm.so.6`, comparing
//! outputs byte-for-byte against host glibc.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    missing_docs
)]

#[path = "../../../core/tests/support/skip_note.rs"]
mod skip_note;
#[path = "../../../core/tests/support/timeout.rs"]
mod timeout;

use std::collections::BTreeSet;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};

const CORPUS_MANIFEST: &str = "validation/bincompat-corpus.tsv";
const VALID_KINDS: [&str; 5] = ["host-bin", "symver-c", "cxx-shared", "ld-audit", "copy-reloc"];
const HOST_LIB_DIRS: [&str; 6] = [
    "/usr/lib/x86_64-linux-gnu",
    "/lib/x86_64-linux-gnu",
    "/usr/lib64",
    "/lib64",
    "/usr/lib",
    "/lib",
];

const COVERED_IDS: [&str; 17] = [
    "host-true",
    "host-echo",
    "host-awk",
    "host-sed",
    "host-grep",
    "host-sort",
    "host-wc",
    "host-env",
    "host-printf",
    "host-find",
    "host-perl",
    "host-python3",
    "symver-libm-compat",
    "symver-libc-compat",
    "copy-reloc-res",
    "ld-audit-callbacks",
    "cxx-libstdcxx-mt-eh",
];

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn products_dir() -> PathBuf {
    let lib = root().join("target/niji");
    for p in ["ld-linux-x86-64.so.2", "libc.so.6", "libm.so.6"] {
        assert!(lib.join(p).exists(), "{p} is missing from target/niji: run `cargo xtask so`");
    }
    lib.canonicalize().unwrap()
}

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        static SEQ: AtomicU32 = AtomicU32::new(0);
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("niji-bincompat-{tag}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn build_lib_path(products: &Path, extra_dirs: &[PathBuf]) -> String {
    let mut dirs: Vec<String> = vec![products.display().to_string()];
    for d in extra_dirs {
        let s = d.display().to_string();
        if d.is_dir() && !dirs.contains(&s) {
            dirs.push(s);
        }
    }
    for d in HOST_LIB_DIRS {
        let p = Path::new(d);
        if p.is_dir() && !dirs.iter().any(|x| x == d) {
            dirs.push(d.to_string());
        }
    }
    dirs.join(":")
}

fn run_with_stdin(cmd: &mut Command, stdin_bytes: &[u8]) -> Output {
    cmd.stdin(if stdin_bytes.is_empty() { Stdio::null() } else { Stdio::piped() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd.spawn().unwrap();
    if !stdin_bytes.is_empty() {
        let mut inp = child.stdin.take().unwrap();
        inp.write_all(stdin_bytes).unwrap();
    }
    child.wait_with_output().unwrap()
}

fn run_pair_cmd(
    program: &Path,
    args: &[&str],
    env: &[(&str, &str)],
    stdin_bytes: &[u8],
    niji: Option<(&Path, &str)>,
) -> Output {
    let mut cmd = Command::new("timeout");
    cmd.arg(timeout::secs(60)).arg("env").arg("LC_ALL=C").arg("PATH=/usr/bin:/bin");
    for (k, v) in env {
        cmd.arg(format!("{k}={v}"));
    }
    if let Some((ldso, lib_path)) = niji {
        cmd.arg(ldso).args(["--library-path", lib_path]);
    }
    cmd.arg(program).args(args).env_clear().env("PATH", "/usr/bin:/bin");
    run_with_stdin(&mut cmd, stdin_bytes)
}

fn assert_loads_niji_core_libs(ldso: &Path, products: &Path, lib_path: &str, prog: &Path) {
    let o = Command::new("timeout")
        .arg(timeout::secs(60))
        .arg(ldso)
        .args(["--library-path", lib_path, "--list"])
        .arg(prog)
        .env_clear()
        .env("LC_ALL", "C")
        .env("PATH", "/usr/bin:/bin")
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&o.stdout);
    let stderr = String::from_utf8_lossy(&o.stderr);
    assert!(o.status.success(), "ld.so --list failed for {}: {stderr}\n{stdout}", prog.display());
    let prefix = format!("{}/", products.display());
    let check_lib = |soname: &str, required: bool| {
        let hit = stdout.lines().find(|l| l.trim_start().starts_with(&format!("{soname} => ")));
        if let Some(line) = hit {
            let resolved = line.split("=> ").nth(1).unwrap_or("").trim();
            assert!(
                resolved.starts_with(&prefix),
                "{}: {soname} resolved outside target/niji ({resolved}); list:\n{stdout}",
                prog.display()
            );
        } else if required {
            panic!("{}: {soname} missing from ld.so --list:\n{stdout}", prog.display());
        }
    };
    check_lib("libc.so.6", true);
    check_lib("libm.so.6", false);
}

fn first_line_diff(got: &[u8], want: &[u8]) -> String {
    let g_text = String::from_utf8_lossy(got);
    let w_text = String::from_utf8_lossy(want);
    let g_lines: Vec<&str> = g_text.lines().collect();
    let w_lines: Vec<&str> = w_text.lines().collect();
    let max = g_lines.len().max(w_lines.len());
    for i in 0..max {
        let gl = g_lines.get(i).copied();
        let wl = w_lines.get(i).copied();
        if gl != wl {
            return format!("line {}: libniji={gl:?} vs ref={wl:?}", i + 1);
        }
    }
    format!("byte diff: libniji len={} vs ref len={}", got.len(), want.len())
}

fn assert_outputs_match(label: &str, want: &Output, got: &Output) {
    assert_eq!(
        got.status.code(),
        want.status.code(),
        "{label}: exit code mismatch (libniji {:?} vs reference {:?})\nlibniji stderr:\n{}\nref stderr:\n{}",
        got.status,
        want.status,
        String::from_utf8_lossy(&got.stderr),
        String::from_utf8_lossy(&want.stderr)
    );
    if got.stdout != want.stdout {
        let diff = first_line_diff(&got.stdout, &want.stdout);
        panic!(
            "{label}: stdout mismatch ({diff})\nlibniji:\n{}\nreference:\n{}",
            String::from_utf8_lossy(&got.stdout),
            String::from_utf8_lossy(&want.stdout)
        );
    }
    if got.stderr != want.stderr {
        let diff = first_line_diff(&got.stderr, &want.stderr);
        panic!(
            "{label}: stderr mismatch ({diff})\nlibniji:\n{}\nreference:\n{}",
            String::from_utf8_lossy(&got.stderr),
            String::from_utf8_lossy(&want.stderr)
        );
    }
}

fn compile_host(compiler: &str, args: &[&str], src: &Path, out: &Path, tail: &[&str]) {
    let o = Command::new(compiler).args(args).arg(src).arg("-o").arg(out).args(tail).output().unwrap();
    assert!(
        o.status.success(),
        "{compiler} failed for {}:\n{}",
        src.display(),
        String::from_utf8_lossy(&o.stderr)
    );
}

fn readelf_stdout(args: &[&str], file: &Path) -> String {
    let o = Command::new("readelf").args(args).arg(file).output().unwrap();
    assert!(o.status.success(), "readelf {args:?} failed on {}", file.display());
    String::from_utf8_lossy(&o.stdout).into_owned()
}

fn resolve_host_bin(candidates: &[&str]) -> Option<PathBuf> {
    candidates.iter().map(Path::new).find(|p| p.is_file()).map(Path::to_path_buf)
}

/// no spec clause: validates `validation/bincompat-corpus.tsv` schema, clean-room fields, and suite coverage.
#[test]
fn lg19_bincompat_corpus_manifest_is_well_formed_and_covered() {
    let text = std::fs::read_to_string(root().join(CORPUS_MANIFEST)).unwrap();
    let mut lines = text.lines();
    assert_eq!(lines.next(), Some("id\tkind\tsubject\tverifies"), "unexpected header in {CORPUS_MANIFEST}");
    let mut seen = BTreeSet::new();
    for (idx, line) in lines.enumerate() {
        let row_no = idx + 2;
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        let cols: Vec<&str> = line.split('\t').collect();
        assert_eq!(cols.len(), 4, "{CORPUS_MANIFEST}:{row_no}: expected 4 tab-separated columns");
        assert!(cols.iter().all(|c| !c.trim().is_empty()), "{CORPUS_MANIFEST}:{row_no}: empty field");
        assert!(VALID_KINDS.contains(&cols[1]), "{CORPUS_MANIFEST}:{row_no}: invalid kind `{}`", cols[1]);
        assert!(!line.contains("/home/"), "{CORPUS_MANIFEST}:{row_no}: personal home path in manifest");
        assert!(seen.insert(cols[0].to_string()), "{CORPUS_MANIFEST}:{row_no}: duplicate id `{}`", cols[0]);
    }
    let covered: BTreeSet<String> = COVERED_IDS.iter().map(|s| (*s).to_string()).collect();
    assert_eq!(seen, covered, "{CORPUS_MANIFEST} ids must match the suite's covered corpus ids");
}

struct HostUtilityCase<'a> {
    id: &'a str,
    bins: &'a [&'a str],
    args: Vec<String>,
    env: &'a [(&'a str, &'a str)],
    stdin: &'a [u8],
    optional: bool,
}

fn host_utility_cases(find_root: &Path) -> Vec<HostUtilityCase<'static>> {
    let find_str = find_root.display().to_string();
    vec![
        HostUtilityCase {
            id: "host-true",
            bins: &["/bin/true", "/usr/bin/true"],
            args: vec![],
            env: &[],
            stdin: b"",
            optional: false,
        },
        HostUtilityCase {
            id: "host-echo",
            bins: &["/bin/echo", "/usr/bin/echo"],
            args: vec!["libniji".into(), "bincompat".into(), "corpus".into(), "42".into()],
            env: &[],
            stdin: b"",
            optional: false,
        },
        HostUtilityCase {
            id: "host-awk",
            bins: &["/usr/bin/gawk", "/usr/bin/awk"],
            args: vec!["{ s += $2; c++ } END { printf \"count=%d sum=%.1f\\n\", c, s }".into()],
            env: &[],
            stdin: b"alpha 1.5\nbeta 2.5\ngamma 6.0\n",
            optional: false,
        },
        HostUtilityCase {
            id: "host-sed",
            bins: &["/usr/bin/sed", "/bin/sed"],
            args: vec!["-E".into(), "s/([a-z]+)=([0-9]+)/[\\1:\\2]/g".into()],
            env: &[],
            stdin: b"foo=12 bar=34\nbaz=567\n",
            optional: false,
        },
        HostUtilityCase {
            id: "host-grep",
            bins: &["/usr/bin/grep", "/bin/grep"],
            args: vec!["-nE".into(), "^(alpha|gamma)[0-9]+$".into()],
            env: &[],
            stdin: b"alpha10\nbeta20\ngamma30\ndelta40\n",
            optional: false,
        },
        HostUtilityCase {
            id: "host-sort",
            bins: &["/usr/bin/sort", "/bin/sort"],
            args: vec!["-t:".into(), "-k2,2n".into(), "-k1,1".into()],
            env: &[],
            stdin: b"pear:10\napple:2\nplum:2\nfig:100\n",
            optional: false,
        },
        HostUtilityCase {
            id: "host-wc",
            bins: &["/usr/bin/wc", "/bin/wc"],
            args: vec!["-l".into(), "-w".into(), "-c".into()],
            env: &[],
            stdin: b"one two three\nfour five\n",
            optional: false,
        },
        HostUtilityCase {
            id: "host-env",
            bins: &["/usr/bin/env", "/bin/env"],
            args: vec!["-i".into(), "ALPHA=1".into(), "BETA=two".into(), "GAMMA=3".into()],
            env: &[],
            stdin: b"",
            optional: false,
        },
        HostUtilityCase {
            id: "host-printf",
            bins: &["/usr/bin/printf", "/bin/printf"],
            args: vec!["%s %04d 0x%x %.2f\\n".into(), "item".into(), "42".into(), "255".into(), "3.14159".into()],
            env: &[],
            stdin: b"",
            optional: false,
        },
        HostUtilityCase {
            id: "host-find",
            bins: &["/usr/bin/find", "/bin/find"],
            args: vec![find_str, "-type".into(), "f".into(), "-name".into(), "*.txt".into()],
            env: &[],
            stdin: b"",
            optional: false,
        },
        HostUtilityCase {
            id: "host-perl",
            bins: &["/usr/bin/perl"],
            args: vec![
                "-e".into(),
                "my @a = sort qw(delta alpha gamma beta); printf \"%s %.4f\\n\", join(\",\", @a), sqrt(2.0);".into(),
            ],
            env: &[],
            stdin: b"",
            optional: true,
        },
        HostUtilityCase {
            id: "host-python3",
            bins: &["/usr/bin/python3"],
            args: vec![
                "-S".into(),
                "-I".into(),
                "-c".into(),
                "import math, json; print(json.dumps({'v': round(math.sqrt(2.0), 6), 's': sorted(['c', 'a', 'b'])}, sort_keys=True))".into(),
            ],
            env: &[("PYTHONHASHSEED", "0")],
            stdin: b"",
            optional: true,
        },
    ]
}

/// Clauses: `s0_6_c0_6_0`, `s27_1_g_0` (unmodified host glibc-linked binaries run under libniji's
/// `ld-linux-x86-64.so.2` + `libc.so.6` + `libm.so.6` match host glibc byte-for-byte).
#[test]
fn lg19_unmodified_host_utilities_match_reference() {
    let products = products_dir();
    let ldso = products.join("ld-linux-x86-64.so.2");
    let lib_path = build_lib_path(&products, &[]);
    let tmp = TempDir::new("host-utils");
    let find_sub = tmp.path().join("tree/sub");
    std::fs::create_dir_all(&find_sub).unwrap();
    std::fs::write(find_sub.join("leaf.txt"), b"ok\n").unwrap();

    for case in host_utility_cases(&tmp.path().join("tree")) {
        let Some(bin) = resolve_host_bin(case.bins) else {
            if case.optional {
                continue;
            }
            panic!("{}: none of {:?} exist on host", case.id, case.bins);
        };
        assert_loads_niji_core_libs(&ldso, &products, &lib_path, &bin);
        let arg_refs: Vec<&str> = case.args.iter().map(String::as_str).collect();
        let want = run_pair_cmd(&bin, &arg_refs, case.env, case.stdin, None);
        assert_eq!(want.status.code(), Some(0), "{}: reference run failed: {want:?}", case.id);
        let got = run_pair_cmd(&bin, &arg_refs, case.env, case.stdin, Some((&ldso, &lib_path)));
        assert_outputs_match(case.id, &want, &got);
    }
}

const SYMVER_LIBM_SRC: &str = r#"
#define _GNU_SOURCE
#include <math.h>
#include <stdio.h>

extern double fmod_225(double, double);
__asm__(".symver fmod_225, fmod@GLIBC_2.2.5");
extern double exp_225(double);
__asm__(".symver exp_225, exp@GLIBC_2.2.5");
extern double log_225(double);
__asm__(".symver log_225, log@GLIBC_2.2.5");
extern double log2_225(double);
__asm__(".symver log2_225, log2@GLIBC_2.2.5");
extern int totalorder_225(double, double);
__asm__(".symver totalorder_225, totalorder@GLIBC_2.25");
struct compat_exception { int type; char *name; double arg1, arg2, retval; };
extern int matherr_225(struct compat_exception *);
__asm__(".symver matherr_225, matherr@GLIBC_2.2.5");
extern int lib_version_225;
__asm__(".symver lib_version_225, _LIB_VERSION@GLIBC_2.2.5");

int main(void) {
    volatile double neg = -1.0;
    double r_log = log_225(neg);
    double r_log2 = log2_225(neg);
    struct compat_exception exc = { 1, "probe", 0.0, 0.0, 1.5 };
    int mr = matherr_225(&exc);
    printf("lib_version=%d\n", lib_version_225);
    printf("matherr=%d\n", mr);
    printf("fmod=%.4f,%.4f\n", fmod_225(5.5, 2.0), fmod_225(-7.5, 2.0));
    printf("exp=%.12f,%.12f\n", exp_225(0.0), exp_225(1.0));
    printf("log=%.6f,nan=%d,sign=%d\n", log_225(1.0), isnan(r_log) ? 1 : 0, signbit(r_log) ? 1 : 0);
    printf("log2=%.6f,nan=%d,sign=%d\n", log2_225(8.0), isnan(r_log2) ? 1 : 0, signbit(r_log2) ? 1 : 0);
    printf("totalorder=%d,%d,%d,%d\n",
           totalorder_225(-0.0, 0.0) != 0,
           totalorder_225(0.0, -0.0) != 0,
           totalorder_225(-2.0, 1.0) != 0,
           totalorder_225(1.0, -2.0) != 0);
    return 0;
}
"#;

const SYMVER_LIBC_SRC: &str = r#"
#define _GNU_SOURCE
#include <aio.h>
#include <errno.h>
#include <fcntl.h>
#include <ftw.h>
#include <pthread.h>
#include <regex.h>
#include <sched.h>
#include <signal.h>
#include <spawn.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

typedef int (*nftw_cb_t)(const char *, const struct stat *, int, struct FTW *);
extern int nftw_225(const char *, nftw_cb_t, int, int);
__asm__(".symver nftw_225, nftw@GLIBC_2.2.5");
extern int regexec_225(const regex_t *, const char *, size_t, regmatch_t *, int);
__asm__(".symver regexec_225, regexec@GLIBC_2.2.5");
extern int posix_spawn_225(pid_t *, const char *, const posix_spawn_file_actions_t *,
                           const posix_spawnattr_t *, char *const[], char *const[]);
__asm__(".symver posix_spawn_225, posix_spawn@GLIBC_2.2.5");
extern int timer_create_225(clockid_t, struct sigevent *, int *);
__asm__(".symver timer_create_225, timer_create@GLIBC_2.2.5");
extern int timer_delete_225(int);
__asm__(".symver timer_delete_225, timer_delete@GLIBC_2.2.5");
extern int lio_listio_225(int, struct aiocb *const[], int, struct sigevent *);
__asm__(".symver lio_listio_225, lio_listio@GLIBC_2.2.5");
extern int sched_getaffinity_233(pid_t, cpu_set_t *);
__asm__(".symver sched_getaffinity_233, sched_getaffinity@GLIBC_2.3.3");
extern int pthread_sigmask_225(int, const sigset_t *, sigset_t *);
__asm__(".symver pthread_sigmask_225, pthread_sigmask@GLIBC_2.2.5");
extern void quick_exit_210(int) __attribute__((noreturn));
__asm__(".symver quick_exit_210, quick_exit@GLIBC_2.10");
extern int __cxa_thread_atexit_impl(void (*)(void *), void *, void *);
extern void *__dso_handle;

static int nftw_visits;
static int cb_count(const char *p, const struct stat *sb, int t, struct FTW *f) {
    (void)p; (void)sb; (void)t; (void)f;
    nftw_visits++;
    return 0;
}
static int cb_ret2(const char *p, const struct stat *sb, int t, struct FTW *f) {
    (void)p; (void)sb; (void)t; (void)f;
    nftw_visits++;
    return 2;
}
static void put_raw(const char *s) {
    size_t n = strlen(s);
    (void)!write(1, s, n);
}
static void qh1(void) { put_raw("[qh1]"); }
static void qh2(void) { put_raw("[qh2]"); }
static void tls_dtor(void *arg) { (void)arg; put_raw("[tls]"); }

int main(int argc, char **argv) {
    if (argc != 3) return 99;
    const char *walk_dir = argv[1];
    const char *script_path = argv[2];

    nftw_visits = 0;
    int r_nftw1 = nftw_225(walk_dir, cb_count, 8, 0x20);
    int v1 = nftw_visits;
    nftw_visits = 0;
    int r_nftw2 = nftw_225(walk_dir, cb_ret2, 8, 0x10);
    int v2 = nftw_visits;
    printf("nftw=%d,%d,%d,%d\n", r_nftw1, v1, r_nftw2, v2);

    regex_t re;
    if (regcomp(&re, "^abc$", 0) != 0) return 10;
    regmatch_t pm[1];
    int r_re1 = regexec_225(&re, "abc", 1, pm, 0x80);
    int r_re2 = regexec_225(&re, "abc", 0, NULL, REG_NOTBOL);
    regfree(&re);
    printf("regexec=%d,%d,%d,%d\n", r_re1, (int)pm[0].rm_so, (int)pm[0].rm_eo, r_re2);

    char *sp_argv[] = { (char *)script_path, NULL };
    char *sp_envp[] = { "PATH=/usr/bin:/bin", NULL };
    pid_t sp_pid = -1;
    int r_sp = posix_spawn_225(&sp_pid, script_path, NULL, NULL, sp_argv, sp_envp);
    int sp_st = 0;
    if (r_sp == 0) waitpid(sp_pid, &sp_st, 0);
    printf("posix_spawn=%d,%d\n", r_sp, WIFEXITED(sp_st) ? WEXITSTATUS(sp_st) : -1);

    int tslot[2] = { 0x11111111, 0x22222222 };
    struct sigevent sev;
    memset(&sev, 0, sizeof(sev));
    sev.sigev_notify = SIGEV_NONE;
    int r_tc = timer_create_225(CLOCK_MONOTONIC, &sev, &tslot[0]);
    int guard_ok = (tslot[1] == 0x22222222) ? 1 : 0;
    int r_td = (r_tc == 0) ? timer_delete_225(tslot[0]) : -1;
    printf("timer=%d,%d,%d\n", r_tc, guard_ok, r_td);

    int zfd = open("/dev/zero", O_RDONLY);
    if (zfd < 0) return 11;
    unsigned char zbuf[4] = { 0x55, 0x55, 0x55, 0x55 };
    unsigned char bbuf[4] = { 0x77, 0x77, 0x77, 0x77 };
    struct aiocb cbs[2];
    memset(cbs, 0, sizeof(cbs));
    cbs[0].aio_fildes = zfd;
    cbs[0].aio_lio_opcode = LIO_READ;
    cbs[0].aio_buf = zbuf;
    cbs[0].aio_nbytes = sizeof(zbuf);
    cbs[0].aio_sigevent.sigev_notify = SIGEV_NONE;
    cbs[1].aio_fildes = -1;
    cbs[1].aio_lio_opcode = LIO_READ;
    cbs[1].aio_buf = bbuf;
    cbs[1].aio_nbytes = sizeof(bbuf);
    cbs[1].aio_sigevent.sigev_notify = SIGEV_NONE;
    struct aiocb *list[2] = { &cbs[0], &cbs[1] };
    int r_lio = lio_listio_225(LIO_NOWAIT, list, 2, NULL);
    if (r_lio == 0) {
        for (int i = 0; i < 2; i++) {
            const struct aiocb *one[1] = { list[i] };
            while (aio_error(list[i]) == EINPROGRESS) aio_suspend(one, 1, NULL);
        }
    }
    int r_err0 = aio_error(&cbs[0]);
    ssize_t r_ret0 = aio_return(&cbs[0]);
    int r_err1 = (aio_error(&cbs[1]) == EBADF) ? 1 : 0;
    ssize_t r_ret1 = aio_return(&cbs[1]);
    errno = 0;
    int r_bad = lio_listio_225(99, list, 1, NULL);
    int bad_e = (errno == EINVAL) ? 1 : 0;
    close(zfd);
    printf("lio=%d,%d,%zd,%d,%zd,%d,%d,%u\n", r_lio, r_err0, r_ret0, r_err1, r_ret1,
           r_bad, bad_e, (unsigned)(zbuf[0] | zbuf[1] | zbuf[2] | zbuf[3]));

    cpu_set_t mask;
    memset(&mask, 0, sizeof(mask));
    int r_aff = sched_getaffinity_233(0, &mask);
    int any_cpu = (CPU_COUNT(&mask) > 0) ? 1 : 0;
    printf("sched_getaffinity=%d,%d\n", r_aff, any_cpu);

    sigset_t set, cur;
    sigemptyset(&set);
    sigemptyset(&cur);
    sigaddset(&set, SIGUSR1);
    int r_sm1 = pthread_sigmask_225(SIG_BLOCK, &set, NULL);
    int r_sm2 = pthread_sigmask_225(SIG_BLOCK, NULL, &cur);
    int blk = sigismember(&cur, SIGUSR1);
    int r_sm3 = pthread_sigmask_225(SIG_UNBLOCK, &set, NULL);
    int r_sm4 = pthread_sigmask_225(SIG_BLOCK, NULL, &cur);
    int unblk = sigismember(&cur, SIGUSR1);
    int r_sm_bad = (pthread_sigmask_225(99, &set, NULL) == EINVAL) ? 1 : 0;
    printf("pthread_sigmask=%d,%d,%d,%d,%d,%d,%d\n",
           r_sm1, r_sm2, blk, r_sm3, r_sm4, unblk, r_sm_bad);

    fflush(stdout);
    pid_t qpid = fork();
    if (qpid == 0) {
        at_quick_exit(qh1);
        at_quick_exit(qh2);
        __cxa_thread_atexit_impl(tls_dtor, NULL, &__dso_handle);
        quick_exit_210(7);
    }
    int qst = 0;
    waitpid(qpid, &qst, 0);
    printf("\nquick_exit=%d\n", WIFEXITED(qst) ? WEXITSTATUS(qst) : -1);
    return 0;
}
"#;

fn assert_dynsyms_bound(exe: &Path, expected: &[&str]) {
    let syms = readelf_stdout(&["--dyn-syms", "-W"], exe);
    for want in expected {
        assert!(
            syms.lines().any(|l| l.contains(" UND ") && l.contains(&format!(" {want}"))),
            "{} does not bind `{want}` as an undefined compat symbol:\n{syms}",
            exe.display()
        );
    }
}

fn assert_compat_object_bound(exe: &Path, expected: &str) {
    let syms = readelf_stdout(&["--dyn-syms", "-W"], exe);
    let relocs = readelf_stdout(&["-rW"], exe);
    let in_dynsym = syms.lines().any(|l| l.contains(&format!(" {expected}")));
    let in_reloc = relocs
        .lines()
        .any(|l| (l.contains("R_X86_64_COPY") || l.contains("R_X86_64_GLOB_DAT")) && l.contains(expected));
    assert!(
        in_dynsym && in_reloc,
        "{} does not bind compat object `{expected}` via COPY or GLOB_DAT:\n-- dyn-syms --\n{syms}\n-- relocs --\n{relocs}",
        exe.display()
    );
}

/// Clauses: `s0_6_c0_6_0`, `s10_0_c2_0` (host-glibc-compiled `.symver` binaries binding legacy
/// `@GLIBC_2.2.5`, `@GLIBC_2.3.3`, `@GLIBC_2.10`, and `@GLIBC_2.25` compat symbols run unmodified
/// under libniji's loader and match host glibc).
#[test]
fn lg19_host_glibc_compiled_compat_symver_binaries_match_reference() {
    for tool in ["cc", "readelf"] {
        if skip_note::missing(tool) {
            skip_note::skipped(&format!("skipped: no {tool}"));
            return;
        }
    }
    let products = products_dir();
    let ldso = products.join("ld-linux-x86-64.so.2");
    let lib_path = products.display().to_string();
    let tmp = TempDir::new("symver");

    let libm_c = tmp.path().join("symver_libm.c");
    let libm_exe = tmp.path().join("symver_libm");
    std::fs::write(&libm_c, SYMVER_LIBM_SRC).unwrap();
    compile_host("cc", &["-std=gnu17", "-O1", "-fno-builtin"], &libm_c, &libm_exe, &["-lm"]);
    assert_dynsyms_bound(
        &libm_exe,
        &[
            "fmod@GLIBC_2.2.5",
            "exp@GLIBC_2.2.5",
            "log@GLIBC_2.2.5",
            "log2@GLIBC_2.2.5",
            "totalorder@GLIBC_2.25",
            "matherr@GLIBC_2.2.5",
        ],
    );
    assert_compat_object_bound(&libm_exe, "_LIB_VERSION@GLIBC_2.2.5");
    assert_loads_niji_core_libs(&ldso, &products, &lib_path, &libm_exe);
    let want_libm = run_pair_cmd(&libm_exe, &[], &[], b"", None);
    assert_eq!(want_libm.status.code(), Some(0), "symver-libm-compat reference failed: {want_libm:?}");
    let got_libm = run_pair_cmd(&libm_exe, &[], &[], b"", Some((&ldso, &lib_path)));
    assert_outputs_match("symver-libm-compat", &want_libm, &got_libm);

    let walk_dir = tmp.path().join("walk");
    std::fs::create_dir_all(&walk_dir).unwrap();
    std::fs::write(walk_dir.join("entry.txt"), b"x").unwrap();
    let script = tmp.path().join("noshebang.sh");
    std::fs::write(&script, b"exit 17\n").unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();

    let libc_c = tmp.path().join("symver_libc.c");
    let libc_exe = tmp.path().join("symver_libc");
    std::fs::write(&libc_c, SYMVER_LIBC_SRC).unwrap();
    compile_host("cc", &["-std=gnu17", "-O1", "-fno-builtin", "-pthread"], &libc_c, &libc_exe, &[]);
    assert_dynsyms_bound(
        &libc_exe,
        &[
            "nftw@GLIBC_2.2.5",
            "regexec@GLIBC_2.2.5",
            "posix_spawn@GLIBC_2.2.5",
            "timer_create@GLIBC_2.2.5",
            "timer_delete@GLIBC_2.2.5",
            "lio_listio@GLIBC_2.2.5",
            "sched_getaffinity@GLIBC_2.3.3",
            "pthread_sigmask@GLIBC_2.2.5",
            "quick_exit@GLIBC_2.10",
        ],
    );
    assert_loads_niji_core_libs(&ldso, &products, &lib_path, &libc_exe);
    let walk_s = walk_dir.display().to_string();
    let script_s = script.display().to_string();
    let args = [walk_s.as_str(), script_s.as_str()];
    let want_libc = run_pair_cmd(&libc_exe, &args, &[], b"", None);
    assert_eq!(want_libc.status.code(), Some(0), "symver-libc-compat reference failed: {want_libc:?}");
    let got_libc = run_pair_cmd(&libc_exe, &args, &[], b"", Some((&ldso, &lib_path)));
    assert_outputs_match("symver-libc-compat", &want_libc, &got_libc);
}

const COPY_RELOC_RES_SRC: &str = r#"
#include <stddef.h>
#include <stdio.h>

extern unsigned char compat_res[568];
__asm__(".symver compat_res, _res@GLIBC_2.2.5");
extern void *__res_state(void);
extern int __res_init(void);

int main(void) {
    int before_zero = 1;
    for (size_t i = 0; i < sizeof(compat_res); i++) {
        if (compat_res[i] != 0) { before_zero = 0; break; }
    }
    int eq = (__res_state() == (void *)compat_res) ? 1 : 0;
    int rc = __res_init();
    int after_nonzero = 0;
    for (size_t i = 0; i < sizeof(compat_res); i++) {
        if (compat_res[i] != 0) { after_nonzero = 1; break; }
    }
    printf("before_zero=%d eq=%d init_rc=%d after_nonzero=%d\n",
           before_zero, eq, rc, after_nonzero);
    return (before_zero && eq && rc == 0 && after_nonzero) ? 0 : 1;
}
"#;

const AUDIT_DSO_SRC: &str = r#"
static long sys3(long n, long a, long b, long c) {
    long r;
    __asm__ volatile("syscall" : "=a"(r) : "a"(n), "D"(a), "S"(b), "d"(c) : "rcx", "r11", "memory");
    return r;
}
static unsigned long slen(const char *s) {
    unsigned long n = 0;
    while (s && s[n]) n++;
    return n;
}
static int seq(const char *a, const char *b) {
    if (!a || !b) return 0;
    while (*a && *b && *a == *b) { a++; b++; }
    return *a == *b;
}
static int ends_with(const char *s, const char *suf) {
    unsigned long ls = slen(s), lf = slen(suf);
    if (lf > ls) return 0;
    return seq(s + (ls - lf), suf);
}
static void put_line(const char *s) {
    sys3(1, 1, (long)s, (long)slen(s));
    sys3(1, 1, (long)"\n", 1);
}

#define LA_FLG_BINDTO 1U
#define LA_FLG_BINDFROM 2U
#define LA_SYMB_NOPLTENTER 1U
#define LA_SYMB_NOPLTEXIT 2U

struct link_map_t {
    unsigned long l_addr;
    const char *l_name;
    void *l_ld;
    struct link_map_t *l_next;
    struct link_map_t *l_prev;
};

typedef struct {
    unsigned int st_name;
    unsigned char st_info;
    unsigned char st_other;
    unsigned short st_shndx;
    unsigned long st_value;
    unsigned long st_size;
} Elf64_Sym_t;

static int audit_replacement_fn(void) { return 42; }

unsigned int la_version(unsigned int v) {
    if (v == 2U) put_line("aud:ver=2");
    else put_line("aud:ver=other");
    return v;
}

unsigned int la_objopen(struct link_map_t *map, long lmid, unsigned long *cookie) {
    (void)lmid;
    *cookie = 1UL;
    const char *nm = (map && map->l_name) ? map->l_name : "";
    if (nm[0] == 0 || ends_with(nm, "/audit_prog")) {
        put_line("aud:open:prog");
    } else if (ends_with(nm, "libaudit_target.so")) {
        put_line("aud:open:libaudit_target.so");
    }
    return LA_FLG_BINDTO | LA_FLG_BINDFROM;
}

unsigned long la_symbind64(Elf64_Sym_t *sym, unsigned int ndx, unsigned long *refcook,
                           unsigned long *defcook, unsigned int *flags, const char *symname) {
    (void)ndx; (void)refcook; (void)defcook;
    *flags |= LA_SYMB_NOPLTENTER | LA_SYMB_NOPLTEXIT;
    if (seq(symname, "audit_target_fn")) {
        put_line("aud:symbind:audit_target_fn");
        return (unsigned long)&audit_replacement_fn;
    }
    return sym->st_value;
}
"#;

const AUDIT_PROG_SRC: &str = r#"
#include <stdio.h>
#include <string.h>
#include <unistd.h>

extern int audit_target_fn(void);

int main(void) {
    char buf[32];
    int n = snprintf(buf, sizeof(buf), "prog:val=%d\n", audit_target_fn());
    if (n > 0) (void)!write(1, buf, (size_t)n);
    return 0;
}
"#;

/// Clauses: `s0_6_c0_6_0`, `s16_4_c_1`, `s27_2_c_0` (`-no-pie` `R_X86_64_COPY` against
/// `_res@GLIBC_2.2.5` aliases `__res_state()`/`__res_init()`, and `LD_AUDIT` callbacks on an
/// unmodified host-glibc binary match host glibc).
#[test]
fn lg19_non_pie_copy_reloc_res_and_ld_audit_on_host_glibc_binary() {
    for tool in ["cc", "readelf"] {
        if skip_note::missing(tool) {
            skip_note::skipped(&format!("skipped: no {tool}"));
            return;
        }
    }
    let products = products_dir();
    let ldso = products.join("ld-linux-x86-64.so.2");
    let base_lib_path = products.display().to_string();
    let tmp = TempDir::new("copy-audit");

    let res_c = tmp.path().join("copy_res.c");
    let res_exe = tmp.path().join("copy_res");
    std::fs::write(&res_c, COPY_RELOC_RES_SRC).unwrap();
    compile_host("cc", &["-std=gnu17", "-O1", "-fno-PIE", "-no-pie", "-fno-builtin"], &res_c, &res_exe, &[]);
    let relocs = readelf_stdout(&["-rW"], &res_exe);
    assert!(
        relocs.lines().any(|l| l.contains("R_X86_64_COPY") && l.contains("_res@GLIBC_2.2.5")),
        "copy_res did not emit R_X86_64_COPY for _res@GLIBC_2.2.5:\n{relocs}"
    );
    assert_loads_niji_core_libs(&ldso, &products, &base_lib_path, &res_exe);
    let want_res = run_pair_cmd(&res_exe, &[], &[], b"", None);
    assert_eq!(want_res.status.code(), Some(0), "copy-reloc-res reference failed: {want_res:?}");
    let got_res = run_pair_cmd(&res_exe, &[], &[], b"", Some((&ldso, &base_lib_path)));
    assert_outputs_match("copy-reloc-res", &want_res, &got_res);

    let target_c = tmp.path().join("audit_target.c");
    let target_so = tmp.path().join("libaudit_target.so");
    std::fs::write(&target_c, "int audit_target_fn(void) { return 10; }\n").unwrap();
    compile_host(
        "cc",
        &["-O1", "-fPIC", "-shared", "-Wl,-soname,libaudit_target.so"],
        &target_c,
        &target_so,
        &[],
    );

    let aud_c = tmp.path().join("libaud.c");
    let aud_so = tmp.path().join("libaud.so");
    std::fs::write(&aud_c, AUDIT_DSO_SRC).unwrap();
    compile_host(
        "cc",
        &["-O1", "-fno-builtin", "-fno-stack-protector", "-fcf-protection=none", "-nostdlib", "-fPIC", "-shared"],
        &aud_c,
        &aud_so,
        &[],
    );

    let prog_c = tmp.path().join("audit_prog.c");
    let prog_exe = tmp.path().join("audit_prog");
    std::fs::write(&prog_c, AUDIT_PROG_SRC).unwrap();
    let ldir = format!("-L{}", tmp.path().display());
    let rpath = format!("-Wl,-rpath,{}", tmp.path().display());
    compile_host(
        "cc",
        &["-std=gnu17", "-O1", "-Wl,-z,now", "-Wl,--no-as-needed"],
        &prog_c,
        &prog_exe,
        &[&ldir, "-laudit_target", &rpath],
    );

    let audit_lib_path = format!("{}:{}", products.display(), tmp.path().display());
    assert_loads_niji_core_libs(&ldso, &products, &audit_lib_path, &prog_exe);
    let aud_path = aud_so.display().to_string();
    let want_aud = run_pair_cmd(&prog_exe, &[], &[("LD_AUDIT", &aud_path)], b"", None);
    assert_eq!(want_aud.status.code(), Some(0), "ld-audit-callbacks reference failed: {want_aud:?}");
    let got_aud = run_pair_cmd(&prog_exe, &[], &[("LD_AUDIT", &aud_path)], b"", Some((&ldso, &audit_lib_path)));
    assert_outputs_match("ld-audit-callbacks", &want_aud, &got_aud);
    let text = String::from_utf8_lossy(&got_aud.stdout);
    assert_eq!(
        text,
        "aud:ver=2\naud:open:prog\naud:open:libaudit_target.so\naud:symbind:audit_target_fn\nprog:val=42\n"
    );
}

const CXX_CORPUS_SRC: &str = r#"
#include <algorithm>
#include <iostream>
#include <mutex>
#include <stdexcept>
#include <string>
#include <thread>
#include <vector>

struct WorkError : std::runtime_error {
    int code;
    WorkError(int c, const std::string &msg) : std::runtime_error(msg), code(c) {}
};

struct Guard {
    int &dtors;
    explicit Guard(int &d) : dtors(d) {}
    ~Guard() { dtors++; }
};

static void throw_work(int tid, int iter, int &dtors) {
    Guard g(dtors);
    throw WorkError(tid * 100 + iter, "err-" + std::to_string(tid) + "-" + std::to_string(iter));
}

int main() {
    std::mutex mu;
    std::vector<std::string> summaries;
    std::vector<std::thread> threads;

    for (int tid = 0; tid < 4; tid++) {
        threads.emplace_back([tid, &mu, &summaries]() {
            std::vector<std::string> items;
            int catches = 0;
            int dtors = 0;
            int sum = 0;
            for (int j = 0; j < 8; j++) {
                items.push_back("t" + std::to_string(tid) + "-" + std::to_string(j));
                try {
                    throw_work(tid, j, dtors);
                } catch (const WorkError &e) {
                    catches++;
                    sum += e.code;
                }
            }
            std::string line = "t" + std::to_string(tid)
                + ":items=" + std::to_string(items.size())
                + ",catches=" + std::to_string(catches)
                + ",dtors=" + std::to_string(dtors)
                + ",sum=" + std::to_string(sum);
            std::lock_guard<std::mutex> lock(mu);
            summaries.push_back(std::move(line));
        });
    }
    for (auto &t : threads) t.join();
    std::sort(summaries.begin(), summaries.end());
    for (const auto &s : summaries) std::cout << s << '\n';

    int oor_caught = 0;
    try {
        std::vector<int> v{1, 2, 3};
        (void)v.at(9);
    } catch (const std::out_of_range &) {
        oor_caught = 1;
    }
    std::cout << "oor=" << oor_caught << '\n';
    return 0;
}
"#;

fn host_libstdcxx_dir() -> Option<PathBuf> {
    let o = Command::new("c++").arg("-print-file-name=libstdc++.so.6").output().ok()?;
    if !o.status.success() {
        return None;
    }
    let path = PathBuf::from(String::from_utf8_lossy(&o.stdout).trim());
    let canonical = path.canonicalize().unwrap_or(path);
    canonical.parent().map(Path::to_path_buf)
}

/// Clauses: `s27_1_c_9`, `s27_1_g_0`, `s22_n_1` (host-compiled C++17 program linked dynamically
/// against host `libstdc++.so.6` runs threads, mutexes, containers, and cross-thread exceptions
/// under libniji's loader matching host glibc).
#[test]
fn lg19_host_glibc_cxx_libstdcxx_threads_and_exceptions_match_reference() {
    for tool in ["c++", "readelf"] {
        if skip_note::missing(tool) {
            skip_note::skipped(&format!("skipped: no {tool}"));
            return;
        }
    }
    let products = products_dir();
    let ldso = products.join("ld-linux-x86-64.so.2");
    let tmp = TempDir::new("cxx-mt-eh");
    let src = tmp.path().join("cxx_corpus.cc");
    let exe = tmp.path().join("cxx_corpus");
    std::fs::write(&src, CXX_CORPUS_SRC).unwrap();
    compile_host("c++", &["-std=c++17", "-O1", "-pthread"], &src, &exe, &[]);

    let dyn_info = readelf_stdout(&["-dW"], &exe);
    assert!(
        dyn_info.contains("[libstdc++.so.6]") && dyn_info.contains("[libc.so.6]"),
        "cxx_corpus must dynamically link libstdc++.so.6 and libc.so.6:\n{dyn_info}"
    );

    let extra: Vec<PathBuf> = host_libstdcxx_dir().into_iter().collect();
    let lib_path = build_lib_path(&products, &extra);
    assert_loads_niji_core_libs(&ldso, &products, &lib_path, &exe);
    let want = run_pair_cmd(&exe, &[], &[], b"", None);
    assert_eq!(want.status.code(), Some(0), "cxx-libstdcxx-mt-eh reference failed: {want:?}");
    let got = run_pair_cmd(&exe, &[], &[], b"", Some((&ldso, &lib_path)));
    assert_outputs_match("cxx-libstdcxx-mt-eh", &want, &got);
}
