//! The overflow user ID (`/proc/sys/kernel/overflowuid`) behind the unmapped-owner clause
//! (D-X.281) is read only for a file whose owner is neither root nor the real user, at most once
//! per process, and a refused read is silent and admits nothing; a refused open of
//! `/proc/self/uid_map` is made once per image (D-X.1007); a failed read is its own answer
//! (unknown), which admits nothing, not even as the loader owner's (D-X.1008); when only the
//! overflow ID cannot be read, `uid_map` alone gives a successful read's answer (D-X.1010). Each case runs in a
//! child of its own (this binary again, `NIJI_TEST_OU_CASE`), whose process-wide cache no other
//! test has touched; opens are counted with `Faulty` plans on `openat`. no spec clause
//! (user_namespaces(7) for the overflow ID and `uid_map`).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing, missing_docs)]

use niji::time::{self, OverflowUid, owner_map, owner_map_in};
use std::os::unix::fs::MetadataExt;
use niji::trust_report::judge_file;
use niji_boundary::sys::CSys;
use niji_kernel::errno::Errno;
use niji_kernel::sys::Sys;
use niji_kernel::testing::Faulty;
use niji_trust::trust::{self, Facts, Identity, Kind, OwnerMap, Reason, Verdict, Who};
use std::process::Command;

#[path = "support/contain.rs"]
mod contain;

const CASE: &str = "NIJI_TEST_OU_CASE";
const ZONE: &[u8] = b"/nonexistent/overflow-uid-test-zone\0";

fn overflow() -> u32 {
    std::fs::read_to_string("/proc/sys/kernel/overflowuid").unwrap().trim().parse().unwrap()
}

/// A 0644 zone file of `uid` (the facts one `fstat` gives; `ino` keeps report keys apart).
fn zone(uid: u32, ino: u64) -> Facts {
    Facts { mode: 0o100_644, uid, size: 100, id: Identity { dev: 1, ino, size: 100, mtime: (2, 3), ctime: (4, 5) } }
}

/// Whether a fresh read (a cache of the test's own) finds the overflow ID unmapped here.
fn unmapped_here() -> bool {
    matches!(owner_map_in(&OverflowUid::new(), &CSys, overflow()), OwnerMap::Unmapped(_))
}

/// The child's work for its case; `ok:<case>` or `skip:<why>` goes to stdout.
/// no spec clause (the entry of the children the tests below start).
#[test]
fn children() {
    let Ok(case) = std::env::var(CASE) else { return };
    match case.as_str() {
        "owners" => owners(),
        "once" => once(),
        "refused" => refused(),
        "uid_map_refused" => uid_map_refused(),
        "uid_map_absent" => uid_map_absent(),
        "loader" => loader(),
        "fallback" => fallback(),
        "both_refused_zone" => both_refused_zone(),
        other => panic!("unknown case {other}"),
    }
}

/// Root's and the real user's files, secure or not, open nothing; a third owner's does try
/// (the control: the counting sees an open).
fn owners() {
    let sys = Faulty::new(CSys);
    assert!(sys.fail("openat", Errno::EACCES, 0, 8));
    assert!(sys.fail("sendto", Errno::EAGAIN, 0, 8));
    let me = sys.getuid();
    for (uid, secure) in [(0, false), (0, true), (me, false)] {
        assert_eq!(judge_file(&sys, Kind::Zone, &zone(uid, 1), secure, ZONE), Verdict::Use, "owner {uid} secure {secure}");
    }
    assert_eq!(sys.injected(), 0, "root's and the real user's files opened something");
    let other = (4242..).find(|u| *u != me && *u != overflow()).unwrap();
    assert_eq!(owner_map(&sys, other), OwnerMap::Unknown, "refused overflowuid and uid_map");
    assert_eq!(sys.injected(), 2, "control: a third owner reads the overflow ID, then uid_map");
    println!("\nok:owners");
}

/// An overflow-owned file passes outside secure mode, and the ID is read once: two verdicts and
/// a third owner's query make exactly the opens of one overflowuid read and two uid_map reads.
fn once() {
    if !unmapped_here() {
        println!("\nskip:the overflow ID is mapped here (needs a user namespace that leaves it unmapped)");
        return;
    }
    let ov = overflow();
    let sys = Faulty::new(CSys);
    // overflowuid, then uid_map per verdict: every open after the third fails and is counted.
    assert!(sys.fail("openat", Errno::ENOENT, 3, 8));
    assert!(sys.fail("sendto", Errno::EAGAIN, 0, 8));
    assert_eq!(judge_file(&sys, Kind::Zone, &zone(ov, 2), false, ZONE), Verdict::Use, "first verdict");
    assert_eq!(judge_file(&sys, Kind::Zone, &zone(ov, 3), false, ZONE), Verdict::Use, "second verdict");
    assert_eq!(owner_map(&sys, ov.wrapping_add(1)), OwnerMap::Mapped);
    assert_eq!(sys.injected(), 0, "the overflow ID was read more than once");
    // A secure process still takes it from no one.
    assert_eq!(judge_file(&sys, Kind::Zone, &zone(ov, 4), true, ZONE), Verdict::Ignored(Reason::Owner));
    println!("\nok:once");
}

/// A refused read gives no owner, no report and no retry, and the refusal stands for the process:
/// the file is not trusted even where a read would have admitted it.
fn refused() {
    let ov = overflow();
    let admits = unmapped_here();
    let sys = Faulty::new(CSys);
    assert!(sys.fail("openat", Errno::EACCES, 0, 8));
    assert!(sys.fail("sendto", Errno::EAGAIN, 0, 8));
    assert_eq!(owner_map(&sys, ov), OwnerMap::Unknown, "refused read");
    assert_eq!(owner_map(&sys, ov), OwnerMap::Unknown, "after a refused read");
    // Two opens refused (overflowuid, then uid_map, D-X.1010), then nothing: no retry, and no
    // report (a report is a `sendto`, counted).
    assert_eq!(sys.injected(), 2, "the refused reads were retried or reported");
    let quiet = Faulty::new(CSys);
    assert!(quiet.fail("sendto", Errno::EAGAIN, 0, 8));
    assert_eq!(judge_file(&quiet, Kind::Zone, &zone(ov, 5), false, ZONE), Verdict::Ignored(Reason::Owner));
    if admits {
        println!("\nok:refused");
    } else {
        println!("\nok:refused (skip: no user namespace, so a read would not have admitted the file either)");
    }
}

/// After the overflow ID was read, a refused open of `/proc/self/uid_map` (a sandbox broker's
/// `EACCES`) is made once: a later overflow-owned query opens nothing and admits nothing.
fn uid_map_refused() {
    let ov = overflow();
    let sys = Faulty::new(CSys);
    // The overflowuid open passes; every open after it is refused and counted.
    assert!(sys.fail("openat", Errno::EACCES, 1, 8));
    assert!(sys.fail("sendto", Errno::EAGAIN, 0, 8));
    let admits = unmapped_here();
    assert_eq!(owner_map(&sys, ov), OwnerMap::Unknown, "refused uid_map");
    assert_eq!(sys.injected(), 1, "control: the first overflow-owned query opens uid_map");
    assert_eq!(owner_map(&sys, ov), OwnerMap::Unknown, "after a refused uid_map");
    assert_eq!(owner_map(&sys, ov), OwnerMap::Unknown, "after a refused uid_map, again");
    assert_eq!(sys.injected(), 1, "a refused uid_map was opened again");
    let quiet = Faulty::new(CSys);
    assert!(quiet.fail("sendto", Errno::EAGAIN, 0, 8));
    // Under `unshare -r` a successful read would admit this file (`admits`): the remembered
    // refusal keeps it out.
    assert_eq!(judge_file(&quiet, Kind::Zone, &zone(ov, 6), false, ZONE), Verdict::Ignored(Reason::Owner));
    if admits {
        println!("\nok:uid_map_refused");
    } else {
        println!("\nok:uid_map_refused (skip: no user namespace, so a read would not have admitted the file either)");
    }
}

/// An absent `/proc/self/uid_map` (`ENOENT`, not a refusal) is not remembered: each
/// overflow-owned query tries the open again.
fn uid_map_absent() {
    let ov = overflow();
    let sys = Faulty::new(CSys);
    assert!(sys.fail("openat", Errno::ENOENT, 1, 8));
    assert!(sys.fail("sendto", Errno::EAGAIN, 0, 8));
    assert_eq!(owner_map(&sys, ov), OwnerMap::Unknown);
    assert_eq!(owner_map(&sys, ov), OwnerMap::Unknown);
    assert_eq!(sys.injected(), 2, "an absent uid_map was taken for a refusal");
    println!("\nok:uid_map_absent");
}

/// A secure process's verdict on an overflow-owned file when the loader too is overflow-owned
/// (root's loader seen from `unshare -r`), each query with a cache of its own and `openat`
/// refused from open number `refuse_from` (`None`: nothing refused).
fn secure_with_overflow_loader(refuse_from: Option<u32>) -> Verdict {
    let ov = overflow();
    let cache = OverflowUid::new();
    let sys = Faulty::new(CSys);
    if let Some(n) = refuse_from {
        assert!(sys.fail("openat", Errno::EACCES, n, 8));
    }
    let who = Who {
        secure: true,
        real_uid: || sys.getuid(),
        loader_owner: || trust::loader_owner_of(ov, |u| owner_map_in(&cache, &sys, u)),
        owner_map: |u| owner_map_in(&cache, &sys, u),
    };
    let v = trust::verdict(Kind::Cache, &zone(ov, 7), who);
    if refuse_from.is_some() {
        assert!(sys.injected() >= 1, "control: the refused open was made");
    }
    v
}

/// An overflow-owned loader whose owner cannot be told mapped (overflowuid refused; uid_map
/// refused) gives a secure process no loader owner: the overflow-owned file is not admitted. A
/// successful read gives what it gave before: admitted when the overflow ID is mapped (the
/// initial namespace), not when it is unmapped (`unshare -r`).
fn loader() {
    assert_eq!(secure_with_overflow_loader(Some(0)), Verdict::Ignored(Reason::Owner), "overflowuid refused");
    assert_eq!(secure_with_overflow_loader(Some(1)), Verdict::Ignored(Reason::Owner), "uid_map refused");
    let unmapped = unmapped_here();
    let read = secure_with_overflow_loader(None);
    // Only overflowuid refused: uid_map alone gives the successful read's verdict (D-X.1010).
    let ov = overflow();
    let cache = OverflowUid::new();
    let sys = Faulty::new(CSys);
    assert!(sys.fail("openat", Errno::EACCES, 0, 1));
    let who = Who {
        secure: true,
        real_uid: || sys.getuid(),
        loader_owner: || trust::loader_owner_of(ov, |u| owner_map_in(&cache, &sys, u)),
        owner_map: |u| owner_map_in(&cache, &sys, u),
    };
    assert_eq!(trust::verdict(Kind::Cache, &zone(ov, 8), who), read, "overflowuid refused, uid_map read");
    assert_eq!(sys.injected(), 1, "control: the overflowuid open was refused");
    assert_eq!(read, if unmapped { Verdict::Ignored(Reason::Owner) } else { Verdict::Use }, "successful read, unmapped {unmapped}");
    if unmapped {
        println!("\nok:loader (skip: the overflow ID is unmapped here, so a successful read admits nothing either)");
    } else {
        println!("\nok:loader");
    }
}

/// A root-owned system zone file with a fixed non-zero offset (seen from `unshare -r`: owned by
/// the overflow ID) and its offset, or why there is none.
fn host_zone() -> Result<(&'static [u8], i64), String> {
    let p: &[u8] = b":/usr/share/zoneinfo/Asia/Tokyo";
    let m = std::fs::metadata("/usr/share/zoneinfo/Asia/Tokyo").map_err(|e| format!("no Asia/Tokyo zone file: {e}"))?;
    if m.uid() != overflow() || !unmapped_here() || m.mode() & 0o022 != 0 {
        return Err("needs a user namespace that leaves the overflow ID unmapped and a host-owned 0644 zone file".into());
    }
    Ok((p, 32_400))
}

/// The offset at 0 of the zone `TZ` selects (0 when it is no zone: UTC).
fn zone_offset(sys: &Faulty<CSys>, tz: &[u8], secure: bool) -> i64 {
    let l = time::load(sys, Some(tz), None, b"/nonexistent\0", secure).unwrap();
    l.zone.as_ref().map_or(0, |z| z.at(0).unwrap().offset)
}

/// overflowuid refused (a sandbox broker's `EACCES`), uid_map readable, inside a user namespace
/// that maps only this user: a root-owned zone file (shown as the overflow ID, which no range
/// covers) is trusted outside secure mode, so local time is the zone; a secure process still
/// takes it from no one (UTC). The real user's own file needs no /proc read.
fn fallback() {
    let (tz, off) = match host_zone() {
        Ok(z) => z,
        Err(why) => return println!("\nskip:{why}"),
    };
    let sys = Faulty::new(CSys);
    // The zone file's open passes; the next (overflowuid) is refused; uid_map then opens.
    assert!(sys.fail("openat", Errno::EACCES, 1, 1));
    assert!(sys.fail("sendto", Errno::EAGAIN, 0, 8));
    assert_eq!(zone_offset(&sys, tz, false), off, "not secure: local time is the zone");
    assert_eq!(sys.injected(), 1, "control: the overflowuid open was refused");
    assert_eq!(zone_offset(&sys, tz, true), 0, "secure: the overflow-owned zone file is not taken");
    // A user-owned file is Mapped from uid_map alone (covered); root's file is Unmapped.
    let me = std::fs::metadata(std::env::current_exe().unwrap()).unwrap().uid();
    assert_eq!(owner_map(&sys, me), OwnerMap::Mapped, "the real user's file");
    assert!(matches!(owner_map(&sys, overflow()), OwnerMap::Unmapped(u) if u.uid() == overflow()), "root's file");
    println!("\nok:fallback");
}

/// overflowuid and uid_map both refused: a root-owned zone file (overflow-owned here) is not
/// trusted (UTC), as before the uid_map fallback (D-X.1008).
fn both_refused_zone() {
    let (tz, _) = match host_zone() {
        Ok(z) => z,
        Err(why) => return println!("\nskip:{why}"),
    };
    let sys = Faulty::new(CSys);
    assert!(sys.fail("openat", Errno::EACCES, 1, 8));
    assert!(sys.fail("sendto", Errno::EAGAIN, 0, 8));
    assert_eq!(zone_offset(&sys, tz, false), 0, "not secure, nothing readable: UTC");
    // Two refused opens (overflowuid, uid_map) and the refusal's report, which is counted too.
    assert!(sys.injected() >= 2, "control: overflowuid and uid_map were refused");
    println!("\nok:both_refused_zone");
}

/// Runs `case` in a child (under a contained `unshare -r` when `userns`); its stdout.
fn spawn(case: &str, userns: bool) -> Option<String> {
    let me = std::env::current_exe().unwrap();
    let mut c = if userns {
        if !contain::user("unshare").args(["-r", "true"]).status().is_ok_and(|s| s.success()) {
            eprintln!("skip: {case} needs `unshare -r` (an unprivileged user namespace), which is not available here");
            return None;
        }
        let mut c = contain::user("unshare");
        c.arg("-r").arg(&me);
        c
    } else {
        Command::new(&me)
    };
    let o = c.args(["--exact", "children", "--nocapture", "--test-threads=1"]).env(CASE, case).output().unwrap();
    let out = String::from_utf8_lossy(&o.stdout).into_owned();
    assert!(o.status.success(), "{case}: {out}\n{}", String::from_utf8_lossy(&o.stderr));
    Some(out)
}

fn expect(case: &str, userns: bool) {
    let Some(out) = spawn(case, userns) else { return };
    if let Some(why) = out.lines().find_map(|l| l.strip_prefix("skip:")) {
        eprintln!("skip: {case}: {why}");
        return;
    }
    assert!(out.lines().any(|l| l.starts_with(&format!("ok:{case}"))), "{case}: {out}");
    if let Some(l) = out.lines().find(|l| l.contains("(skip:")) {
        eprintln!("{l}");
    }
}

/// no spec clause (D-X.1007: only an owner neither root nor the real user reads the overflow ID).
#[test]
fn root_and_real_user_files_read_no_overflow_id() {
    expect("owners", false);
}

/// no spec clause (D-X.1007 on D-X.281: the overflow owner passes outside secure mode, one read).
#[test]
fn overflow_owned_file_passes_with_one_read() {
    expect("once", true);
}

/// no spec clause (D-X.1007: a refused read is silent, not retried, and trusts nothing).
#[test]
fn refused_overflow_read_is_silent_and_trusts_nothing() {
    expect("refused", true);
}

/// no spec clause (D-X.1007: a refused uid_map open is made once per image; nothing is admitted,
/// also under `unshare -r`, where a successful read would admit the file).
#[test]
fn refused_uid_map_is_opened_once() {
    expect("uid_map_refused", false);
    expect("uid_map_refused", true);
}

/// no spec clause (D-X.1008: a secure process with an overflow-owned loader whose mapping cannot
/// be read admits no overflow-owned file; a successful read decides as before), in the initial
/// namespace, where a successful read shows the overflow ID mapped.
#[test]
fn overflow_loader_failed_read_admits_nothing() {
    expect("loader", false);
}

/// no spec clause (D-X.1008, as above) under `unshare -r`, where a successful read shows the
/// overflow ID unmapped.
#[test]
fn overflow_loader_failed_read_admits_nothing_in_userns() {
    expect("loader", true);
}

/// no spec clause (D-X.1007: only a refusal of the uid_map open is remembered, not its absence).
#[test]
fn absent_uid_map_is_tried_per_query() {
    expect("uid_map_absent", false);
}

/// no spec clause (D-X.1010: with overflowuid refused and uid_map readable, a root-owned zone
/// file seen from a user namespace is trusted outside secure mode, as a successful read makes it;
/// secure mode still refuses it).
#[test]
fn refused_overflow_read_falls_back_to_uid_map() {
    expect("fallback", true);
}

/// no spec clause (D-X.1008: overflowuid and uid_map both refused admit no overflow-owned zone file).
#[test]
fn refused_overflow_and_uid_map_trust_no_zone_file() {
    expect("both_refused_zone", true);
}

/// no spec clause (user_namespaces(7): `/proc/sys/kernel/overflowuid` parses to the kernel's
/// overflow user ID, trailing newline included).
#[test]
fn overflow_uid_reads_proc_value() {
    assert_eq!(OverflowUid::new().get(&CSys), Some(overflow()));
}
