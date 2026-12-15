//! The report of an ignored file (D-X.254, TRUSTED-FILES-DESIGN section 5): `niji::trust_report`
//! against a datagram socket of the test's own and a private marker directory. Child processes are
//! this binary run again (`NIJI_TEST_TR_CASE`). no spec clause (RFC 3164 for the record's shape).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing, missing_docs)]

#[path = "support/scratch.rs"]
mod scratch;
#[path = "support/timeout.rs"]
mod timeout;

use niji::trust_report::{Outcome, Report, Setting, report_to};
use niji_boundary::sys::CSys;
use niji_kernel::errno::Errno;
use niji_kernel::path::KStr;
use niji_kernel::sys::Sys;
use niji_kernel::testing::Faulty;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixDatagram;
use std::process::Command;

const CASE: &str = "NIJI_TEST_TR_CASE";
const SOCK: &str = "NIJI_TEST_TR_SOCK";
const DIR: &str = "NIJI_TEST_TR_DIR";
const KEY: &str = "NIJI_TEST_TR_KEY";

fn run<S: Sys>(sys: &S, report_key: u128, file: &[u8], how: Setting, sock: &str, dir: &str) -> Outcome {
    let mut s = sock.as_bytes().to_vec();
    s.push(0);
    let r = Report { what: b"ignored", kind: b"cache", key: report_key, file, reason: b"untrusted owner", program: b"/bin/prog" };
    report_to(sys, KStr::from_nul_terminated(&s).unwrap(), dir.as_bytes(), &r, how)
}

/// The shared directory the user's marker directory is made in, under `dir`: 01777, as
/// `/dev/shm` is mounted.
fn marker_parent(dir: &std::path::Path) -> std::path::PathBuf {
    let m = dir.join("shm");
    std::fs::create_dir(&m).unwrap();
    std::fs::set_permissions(&m, std::fs::Permissions::from_mode(0o1777)).unwrap();
    m
}

/// This user's marker directory in `parent`.
fn private(parent: &std::path::Path) -> std::path::PathBuf {
    parent.join(format!("niji-trust-{}", euid()))
}

/// The number of markers in this user's directory in `parent` (none when it is absent).
// FS-ORDER: a count, the same in any order.
fn markers_in(parent: &std::path::Path) -> usize {
    std::fs::read_dir(private(parent)).map_or(0, Iterator::count)
}

fn plain() -> Setting {
    Setting { secure: false, debug: false }
}

/// Whether the kernel ran this process as set-group-ID (it sets `AT_SECURE` then): the real and
/// effective group IDs of `/proc/self/status` differ. (`/proc/self/auxv` of such a process is
/// not readable by its own user: it is not dumpable.)
fn set_group_id_from_status() -> bool {
    let st = std::fs::read_to_string("/proc/self/status").unwrap();
    let gid = st.lines().find_map(|l| l.strip_prefix("Gid:")).unwrap();
    let f: Vec<&str> = gid.split_whitespace().collect();
    f[0] != f[1]
}

/// The child's work: one report; its outcome name goes to stdout.
fn child() -> bool {
    let Ok(case) = std::env::var(CASE) else { return false };
    let key: u128 = std::env::var(KEY).unwrap().parse().unwrap();
    let how = match case.as_str() {
        "secure" => Setting { secure: true, debug: true },
        "sgid" => Setting { secure: set_group_id_from_status(), debug: true },
        _ => plain(),
    };
    let o = run(&CSys, key, b"/var/cache/ld.so.cache", how, &std::env::var(SOCK).unwrap(), &std::env::var(DIR).unwrap());
    println!("{o:?}");
    true
}

fn spawn(case: &str, key: u128, sock: &str, dir: &str, wrap: &[&str]) -> std::process::Output {
    command(case, key, sock, dir, wrap).output().unwrap()
}

/// The child for one report, not yet started (stdout piped).
fn command(case: &str, key: u128, sock: &str, dir: &str, wrap: &[&str]) -> Command {
    let me = std::env::current_exe().unwrap();
    let mut c = match wrap.split_first() {
        Some((w, rest)) => {
            let mut c = Command::new(w);
            c.args(rest).arg(&me);
            c
        }
        None => Command::new(&me),
    };
    c.args(["--exact", "children", "--nocapture"]).env(CASE, case).env(SOCK, sock).env(DIR, dir).env(KEY, key.to_string());
    c.stdout(std::process::Stdio::piped());
    c
}

fn outcome(o: &std::process::Output) -> String {
    String::from_utf8_lossy(&o.stdout).lines().find(|l| ["Sent", "Filtered", "SeenByMarker", "SeenInProcess", "Dropped"].contains(l)).unwrap_or("none").to_owned()
}

fn drain(s: &UnixDatagram) -> Vec<String> {
    s.set_nonblocking(true).unwrap();
    let mut out = vec![];
    let mut b = [0u8; 1024];
    while let Ok(n) = s.recv(&mut b) {
        out.push(String::from_utf8_lossy(&b[..n]).into_owned());
    }
    out
}

/// no spec clause (not a test of its own: the child entry, it does nothing in the parent).
#[test]
fn children() {
    let _ran_as_child = child();
}

#[test]
/// no spec clause (D-X.254; RFC 3164 for the record's shape; D-X.271 for the marker directory):
/// one record per kind and identity, marker rules, secure.
fn reports_once_per_version() {
    let dir = scratch::Scratch::sock_dir("trust-report");
    let sock = (*dir).join("log");
    let log = UnixDatagram::bind(&sock).unwrap();
    let parent = marker_parent(&dir);
    let markers = private(&parent);
    let (s, m) = (sock.to_str().unwrap(), parent.to_str().unwrap());
    let key = 0x1000 + u128::from(std::process::id());

    // 20 processes, one bad file: exactly one record, in the RFC 3164 shape.
    let outs: Vec<_> = (0..20).map(|_| outcome(&spawn("plain", key, s, m, &[]))).collect();
    assert_eq!(outs.iter().filter(|o| *o == "Sent").count(), 1, "one record for 20 processes: {outs:?}");
    assert_eq!(outs.iter().filter(|o| *o == "SeenByMarker").count(), 19, "{outs:?}");
    let got = drain(&log);
    assert_eq!(got.len(), 1, "{got:?}");
    assert!(got[0].starts_with("<82>niji-trust["), "{got:?}");
    assert!(got[0].ends_with("]: ignored /var/cache/ld.so.cache (untrusted owner) for /bin/prog"), "{got:?}");
    // The user's own directory, made 0700, holds the one empty marker, named by the whole key.
    let meta = std::fs::symlink_metadata(&markers).unwrap();
    assert!(meta.is_dir());
    assert_eq!(meta.permissions().mode() & 0o7777, 0o700);
    let names: Vec<_> = std::fs::read_dir(&markers).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    assert_eq!(names, [format!("cache-{key:032x}")]);
    assert_eq!(std::fs::metadata(markers.join(&names[0])).unwrap().len(), 0);

    // A new identity: one more record.
    assert_eq!(outcome(&spawn("plain", key + 1, s, m, &[])), "Sent");
    assert_eq!(drain(&log).len(), 1);

    // No file in the shared parent silences, even a lone link to a file of this user's: another
    // user links one at a marker's name, this user unlinks the original (as shm_unlink and
    // sem_unlink do). Both names, the old one in the parent and a marker's own.
    let own = parent.join("own");
    for (i, name) in [(4u128, format!("niji-trust-{}-cache-{:016x}", euid(), key + 4)), (5, format!("cache-{:032x}", key + 5))] {
        std::fs::write(&own, b"").unwrap();
        std::fs::set_permissions(&own, std::fs::Permissions::from_mode(0o600)).unwrap();
        std::fs::hard_link(&own, parent.join(&name)).unwrap();
        std::fs::remove_file(&own).unwrap();
        assert_eq!(outcome(&spawn("plain", key + i, s, m, &[])), "Sent", "{name}");
        assert_eq!(drain(&log).len(), 1);
    }

    // The marker directory open to the group or to others, sticky or not: no marker counts.
    for mode in [0o770, 0o705, 0o1777] {
        std::fs::set_permissions(&markers, std::fs::Permissions::from_mode(mode)).unwrap();
        assert_eq!(outcome(&spawn("plain", key, s, m, &[])), "Sent", "mode {mode:o}");
        assert_eq!(drain(&log).len(), 1);
    }
    std::fs::set_permissions(&markers, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(outcome(&spawn("plain", key, s, m, &[])), "SeenByMarker", "0700 again");

    // A symbolic link at the directory's name is never followed, even to a directory of this
    // user's that holds the marker: no marker counts.
    let moved = parent.join("moved");
    std::fs::rename(&markers, &moved).unwrap();
    std::os::unix::fs::symlink(&moved, &markers).unwrap();
    assert_eq!(outcome(&spawn("plain", key, s, m, &[])), "Sent", "a symbolic link at the directory's name");
    assert_eq!(drain(&log).len(), 1);
    std::fs::remove_file(&markers).unwrap();
    std::fs::rename(&moved, &markers).unwrap();

    // Concurrent first loads of one version: one record or more, never none.
    let kids: Vec<_> = (0..8).map(|_| command("plain", key + 7, s, m, &[]).spawn().unwrap()).collect();
    let outs: Vec<_> = kids.into_iter().map(|c| outcome(&c.wait_with_output().unwrap())).collect();
    let sent = outs.iter().filter(|o| *o == "Sent").count();
    assert!(sent >= 1 && outs.iter().all(|o| o == "Sent" || o == "SeenByMarker"), "{outs:?}");
    assert_eq!(drain(&log).len(), sent);

    // A secure process: reported, no marker, nothing on stderr.
    let before = markers_in(&parent);
    let o = spawn("secure", key + 3, s, m, &[]);
    assert_eq!(outcome(&o), "Sent");
    assert!(o.stderr.is_empty(), "stderr: {}", String::from_utf8_lossy(&o.stderr));
    assert_eq!(markers_in(&parent), before, "a secure process makes no marker");
    assert_eq!(drain(&log).len(), 1);
}

#[test]
/// no spec clause (D-X.254: the send never waits; a full or absent logger drops the record and the
/// caller goes on; R5, D-X.271: a dropped record leaves no marker and the same process reports it
/// again, so a flood cannot silence later reports).
/// The full-logger report runs in a child; a child still running at the guard's limit was blocked
/// in the send.
fn a_full_or_absent_logger_drops_the_record_without_blocking() {
    use std::io::ErrorKind;
    let dir = scratch::Scratch::sock_dir("trust-report-full");
    let parent = marker_parent(&dir);
    let m = parent.to_str().unwrap();
    let key = 0x2000 + u128::from(std::process::id());

    let markers_left = || markers_in(&parent);

    // Absent: no socket at the path. A dropped record leaves no marker, so the next report of the
    // same version, with a logger there, is sent.
    let absent = (*dir).join("none");
    assert_eq!(outcome(&spawn("plain", key, absent.to_str().unwrap(), m, &[])), "Dropped");
    assert_eq!(markers_left(), 0, "a dropped record keeps no marker");
    let sock = (*dir).join("log");
    let log = UnixDatagram::bind(&sock).unwrap();
    assert_eq!(outcome(&spawn("plain", key, sock.to_str().unwrap(), m, &[])), "Sent");
    assert_eq!(drain(&log).len(), 1);

    // In this process, the send fails once: no marker is made, none is unlinked (an unlink would
    // fail here and be counted), and the same process reports that version again.
    let faulty = Faulty::new(CSys);
    assert!(faulty.fail("sendto", Errno::ECONNREFUSED, 0, 1));
    assert!(faulty.fail("unlinkat", Errno::EPERM, 0, u32::MAX));
    let s = sock.to_str().unwrap();
    assert_eq!(run(&faulty, key + 3, b"/etc/x", plain(), s, m), Outcome::Dropped);
    assert_eq!(faulty.injected(), 1, "the failed send only: nothing unlinked");
    assert_eq!(markers_left(), 1, "no marker for a dropped record");
    assert_eq!(run(&faulty, key + 3, b"/etc/x", plain(), s, m), Outcome::Sent, "reported again");
    assert_eq!(faulty.injected(), 1);
    assert_eq!(drain(&log).len(), 1);
    assert_eq!(markers_left(), 2);
    assert_eq!(run(&CSys, key + 3, b"/etc/x", plain(), s, m), Outcome::SeenInProcess);

    // Full: the logger never reads; fresh senders add one-byte datagrams until a fresh sender's
    // first one is refused (the logger's queue, not a sender's own buffer, is then the limit).
    // Another user can do this to /dev/log; it must not silence the version past the flood.
    let mut fillers = vec![];
    let full = (0..256).any(|_| {
        let f = UnixDatagram::unbound().unwrap();
        f.set_nonblocking(true).unwrap();
        let mut n = 0u32;
        let stop = loop {
            match f.send_to(b"x", &sock) {
                Ok(_) if n < 1_000_000 => n += 1,
                Ok(_) => panic!("a million datagrams queued: no limit to reach"),
                Err(e) => break e,
            }
        };
        assert_eq!(stop.kind(), ErrorKind::WouldBlock, "{stop}");
        fillers.push(f);
        n == 0
    });
    assert!(full, "256 senders did not fill the logger's queue");

    let mut c = command("plain", key + 1, s, m, &[]).spawn().unwrap();
    let base = std::time::Duration::from_secs(20);
    let until = timeout::deadline(base);
    let begun = std::time::Instant::now();
    while c.try_wait().unwrap().is_none() {
        if std::time::Instant::now() > until {
            let _ = c.kill();
            let _ = c.wait();
            panic!("the report blocked on a full logger: {}", timeout::expired("report", 20, begun.elapsed()));
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(outcome(&c.wait_with_output().unwrap()), "Dropped");
    assert_eq!(markers_left(), 2, "no marker for the dropped version");
    drop(fillers);
    assert!(drain(&log).iter().all(|d| d == "x"), "only the fillers' datagrams were queued");
    assert_eq!(outcome(&spawn("plain", key + 1, s, m, &[])), "Sent");
    assert_eq!(drain(&log).len(), 1);
    assert_eq!(markers_left(), 3);
}

/// The effective user ID, read from procfs.
fn euid() -> u32 {
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata("/proc/self").unwrap().uid()
}

#[test]
/// no spec clause (D-X.254: a seccomp filter that kills on socket is never provoked).
fn a_filter_that_kills_on_socket_gets_no_report() {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let src = root.join("tests/oracle/kill_socket_trap.c");
    let dir = scratch::Scratch::sock_dir("trust-report-kill");
    let exe = (*dir).join("trap");
    if !Command::new("cc").arg("-o").arg(&exe).arg(&src).status().is_ok_and(|s| s.success()) {
        eprintln!("skipped: no C compiler for the seccomp trap");
        return;
    }
    let sock = (*dir).join("log");
    let log = UnixDatagram::bind(&sock).unwrap();
    let markers = marker_parent(&dir);
    let o = spawn("plain", 0x77 + u128::from(std::process::id()), sock.to_str().unwrap(), markers.to_str().unwrap(), &[exe.to_str().unwrap()]);
    assert!(o.status.success(), "the child must not be killed: {:?}", o.status);
    assert_eq!(outcome(&o), "Filtered");
    assert!(drain(&log).is_empty());
    assert!(!private(&markers).exists(), "no marker directory when nothing was sent");
}

/// no spec clause (D-X.254). A set-group-ID copy of this test binary (tests/secure_env.rs style):
/// given the secure setting its status file implies, it makes no marker and prints no
/// standard-error line while the record is still sent. (The setting is the test's, from the
/// `Gid:` line: this test does not cover how libniji reads `AT_SECURE`.)
#[test]
fn a_set_group_id_program_leaves_no_marker_and_prints_nothing() {
    let id = |a: &str| String::from_utf8(Command::new("id").arg(a).output().unwrap().stdout).unwrap();
    let egid = id("-g").trim().to_owned();
    let Some(group) = id("-G").split_whitespace().find(|g| *g != egid).map(str::to_owned) else {
        eprintln!("skipped: this user has no supplementary group for a set-group-ID copy");
        return;
    };
    let dir = scratch::Scratch::sock_dir("trust-report-sgid");
    let exe = (*dir).join("copy");
    std::fs::copy(std::env::current_exe().unwrap(), &exe).unwrap();
    assert!(Command::new("chgrp").arg(&group).arg(&exe).status().unwrap().success());
    std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o2755)).unwrap();
    let sock = (*dir).join("log");
    let log = UnixDatagram::bind(&sock).unwrap();
    let markers = marker_parent(&dir);
    let o = Command::new(&exe)
        .args(["--exact", "children", "--nocapture"])
        .env(CASE, "sgid")
        .env(SOCK, &sock)
        .env(DIR, &markers)
        .env(KEY, (0x99 + u128::from(std::process::id())).to_string())
        .output()
        .unwrap();
    assert_eq!(outcome(&o), "Sent", "{}", String::from_utf8_lossy(&o.stdout));
    assert_eq!(drain(&log).len(), 1);
    assert!(o.stderr.is_empty(), "stderr: {}", String::from_utf8_lossy(&o.stderr));
    assert!(!private(&markers).exists(), "a set-group-ID program makes no marker directory");
}
