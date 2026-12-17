//! Which zone a `TZ` value selects (§23.6) through `niji::time::load`, on a scratch zone
//! directory this test builds (no dependence on the host's zone files). Written before the
//! COLD-REWRITE2-cold-02 rewrite and passing on the old code.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing, clippy::arithmetic_side_effects, clippy::as_conversions, missing_docs)]

use niji::time::{self, Loaded, Zone};
use niji_boundary::sys::CSys;
use niji_trust::trust::OwnerMap;
use std::os::unix::fs::MetadataExt;
use std::path::PathBuf;
#[path = "support/scratch.rs"]
mod scratch;

/// A TZif version 1 file with no transitions and one type: `offset`, abbreviation `abbr`.
fn tzif(offset: i32, abbr: &[u8]) -> Vec<u8> {
    let mut f = b"TZif".to_vec();
    f.extend_from_slice(&[0; 16]);
    // isutcnt, isstdcnt, leapcnt, timecnt, typecnt, charcnt
    for n in [0u32, 0, 0, 0, 1, abbr.len() as u32 + 1] {
        f.extend_from_slice(&n.to_be_bytes());
    }
    f.extend_from_slice(&offset.to_be_bytes());
    f.extend_from_slice(&[0, 0]);
    f.extend_from_slice(abbr);
    f.push(0);
    f
}

/// Write a zone file as the system holds one (mode 0644: the loader ignores a file writable by
/// group or others, so the creating umask must not decide).
fn put_file(p: impl AsRef<std::path::Path>, bytes: impl AsRef<[u8]>) -> std::io::Result<()> {
    scratch::write_system_file(p.as_ref(), bytes);
    Ok(())
}

fn scratch() -> PathBuf {
    let d = std::env::temp_dir().join(format!("niji-time-load-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("Area")).unwrap();
    put_file(d.join("Area/Nine"), tzif(32_400, b"NST")).unwrap();
    put_file(d.join("junk"), b"not a zone file").unwrap();
    d
}

fn z(p: &std::path::Path) -> Vec<u8> {
    let mut v = p.to_str().unwrap().as_bytes().to_vec();
    v.push(0);
    v
}

fn zone_of(l: &Loaded) -> &Zone {
    l.zone.as_ref().unwrap_or(l.fixed)
}

fn offset(l: &Loaded) -> i64 {
    zone_of(l).at(0).unwrap().offset
}

fn abbr(l: &Loaded) -> Vec<u8> {
    let zn = zone_of(l);
    zn.name(zn.at(0).unwrap().name).to_vec()
}

#[test]
fn s23_6_c_0() {
    // Clauses: s23_6_c_0, s23_6_c_1, s23_6_c_2, s23_6_c_3 (the selection order of §23.6).
    let d = scratch();
    let dir = d.to_str().unwrap().as_bytes();
    let missing = z(&d.join("absent"));
    let load = |tz: Option<&[u8]>, default: &[u8]| time::load(&CSys, tz, Some(dir), default, false).unwrap();
    // Unset: the default file, kept with its identity; unreadable: UTC, still watched.
    let l = load(None, &z(&d.join("Area/Nine")));
    assert_eq!((offset(&l), abbr(&l)), (32_400, b"NST".to_vec()));
    let (path, id) = l.file.as_ref().unwrap();
    assert_eq!(path.as_slice(), z(&d.join("Area/Nine")).as_slice());
    assert_eq!(*id, time::file_id(&CSys, path.as_slice()));
    assert!(id.is_some());
    let l = load(None, &missing);
    assert!(l.zone.is_none() && core::ptr::eq(l.fixed, &time::UTC), "unset, no file: UTC");
    assert_eq!(l.file.as_ref().map(|(p, id)| (p.as_slice().to_vec(), *id)), Some((missing.clone(), None)));
    // Empty, or only `:`: UTC named Universal.
    for tz in [&b""[..], b":"] {
        let l = load(Some(tz), &missing);
        assert!(l.zone.is_none() && core::ptr::eq(l.fixed, &time::UNIVERSAL), "{tz:?}");
        assert!(l.file.is_none());
    }
    // A name under TZDIR, with or without the colon; an absolute path.
    for tz in [&b"Area/Nine"[..], b":Area/Nine"] {
        let l = load(Some(tz), &missing);
        assert_eq!(offset(&l), 32_400, "{tz:?}");
        assert_eq!(l.file.as_ref().unwrap().0.as_slice(), z(&d.join("Area/Nine")).as_slice());
    }
    let abs = d.join("Area/Nine");
    let l = load(Some(abs.to_str().unwrap().as_bytes()), &missing);
    assert_eq!(offset(&l), 32_400);
    // Not a TZif file (a directory, text, nothing): the value as a rule, else UTC named by
    // its leading name.
    let l = load(Some(b"EST5EDT,M3.2.0,M11.1.0"), &missing);
    assert_eq!((offset(&l), abbr(&l)), (-18_000, b"EST".to_vec()), "a rule");
    assert!(l.file.is_none(), "a rule is not watched");
    for (tz, name) in [(&b"Area"[..], &b"Area"[..]), (b"junk", b"junk"), (b"Nowhere/Else", b"Nowhere"), (b"/abs/absent", b""), (b"12", b"")] {
        let l = load(Some(tz), &missing);
        assert_eq!((offset(&l), abbr(&l)), (0, name.to_vec()), "{tz:?}");
        assert!(l.file.is_none(), "{tz:?}: not watched");
    }
    // TZDIR unset: the system directory (a name that cannot be there).
    let l = time::load(&CSys, Some(b"libniji/No/Such/Zone"), None, &missing, false).unwrap();
    assert_eq!((offset(&l), abbr(&l)), (0, b"libniji".to_vec()));
    assert_eq!(time::ZONEINFO, b"/usr/share/zoneinfo");
    assert_eq!(time::LOCALTIME, b"/etc/localtime\0");
    assert_eq!(time::file_id(&CSys, &missing), None);
    // The size limit (4 MiB, a libniji choice): a zone file padded to the limit is read; one byte
    // more and it is not a zone (the value is then a rule: UTC named by its leading name).
    let mut big = tzif(32_400, b"NST");
    big.resize(4 << 20, 0);
    put_file(d.join("Big"), &big).unwrap();
    assert_eq!(offset(&load(Some(b"Big"), &missing)), 32_400, "a file of the limit is read");
    big.push(0);
    put_file(d.join("Big"), &big).unwrap();
    let l = load(Some(b"Big"), &missing);
    assert_eq!((offset(&l), abbr(&l)), (0, b"Big".to_vec()), "a file over the limit is not a zone");
    let _ = std::fs::remove_dir_all(&d);
}

/// The secure selection (`spec/security/threat-model.md`, the `TZ` row): with `trusted` the
/// scratch directory standing in for the system one, a value names a file only inside it.
#[test]
fn s23_6_c_2_secure_names_files_only_inside_the_zone_directory() {
    // Clauses: s23_6_c_0, s23_6_c_2 (secure mode: the threat model's TZ row; spec/behaviour/dynlink-secure.md).
    let base = std::env::temp_dir().join(format!("niji-time-secure-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let (inside, out, sibling) = (base.join("zi"), base.join("out"), base.join("zi2"));
    for dir in [inside.join("Area"), out.clone(), sibling.clone()] {
        std::fs::create_dir_all(dir).unwrap();
    }
    for f in [inside.join("Area/Nine"), out.join("Nine"), sibling.join("Nine")] {
        put_file(f, tzif(32_400, b"NST")).unwrap();
    }
    let s = |p: &std::path::Path| p.to_str().unwrap().as_bytes().to_vec();
    let dir = s(&inside);
    let missing = z(&base.join("absent"));
    let cat = |a: &[u8], b: &[u8]| [a, b].concat();
    let abs_in = s(&inside.join("Area/Nine"));
    let abs_out = s(&out.join("Nine"));
    // Read: a name, a rule, an absolute path inside (also with `//` and `.` components).
    let read = [b"Area/Nine".to_vec(), b":Area/Nine".to_vec(), abs_in.clone(), cat(b":", &abs_in), cat(&dir, b"//Area/./Nine")];
    // Refused: outside (also a sibling sharing the prefix), through `..`, the value then a rule.
    let up = cat(b"../../../../../../../..", &abs_out);
    let dotdot_abs = cat(&dir, &cat(b"/../zi/", b"Area/Nine"));
    let refused: [(Vec<u8>, &[u8]); 6] = [
        (abs_out.clone(), b""),
        (cat(b":", &abs_out), b""),
        (s(&sibling.join("Nine")), b""),
        (up, b""),
        (b"Area/../Area/Nine".to_vec(), b"Area"),
        (dotdot_abs, b""),
    ];
    // A secure process takes only root's files (the verdict, D-X.254): the system reports every
    // scratch file as root's, so what is read or refused here is decided by the name alone. The
    // user's own file, as it is, is ignored: `zone_file_takes_the_trust_verdict`.
    let as_root = niji_kernel::testing::Faulty::new(CSys);
    as_root.owned_by(0);
    let load_in = |tz: &[u8], tzdir: Option<&[u8]>, trusted: Option<&[u8]>| time::load_in(&as_root, Some(tz), tzdir, &missing, trusted).unwrap();
    for tz in &read {
        let l = load_in(tz, None, Some(&dir));
        assert_eq!((offset(&l), abbr(&l)), (32_400, b"NST".to_vec()), "secure {:?}", String::from_utf8_lossy(tz));
        assert!(l.file.is_some(), "a file zone is watched");
    }
    for (tz, name) in &refused {
        let l = load_in(tz, None, Some(&dir));
        assert_eq!((offset(&l), abbr(&l)), (0, name.to_vec()), "secure {:?} is refused", String::from_utf8_lossy(tz));
        assert!(l.file.is_none(), "refused: no file");
        // Outside secure mode the same value names the same file (`..` resolved under TZDIR).
        let l = load_in(tz, Some(&dir), None);
        assert_eq!(offset(&l), 32_400, "plain {:?} is read", String::from_utf8_lossy(tz));
    }
    // A rule is still a rule, also when a `..` component follows it (no file read).
    assert_eq!((offset(&load_in(b"JST-9", None, Some(&dir))), abbr(&load_in(b"JST-9", None, Some(&dir)))), (32_400, b"JST".to_vec()));
    let l = load_in(b"JST-9/../x", None, Some(&dir));
    assert_eq!((offset(&l), abbr(&l), l.file.is_none()), (32_400, b"JST".to_vec(), true));
    // TZDIR is ignored in secure mode: a relative name resolves under the trusted directory only.
    let l = load_in(b"Nine", Some(&s(&out)), Some(&dir));
    assert_eq!((offset(&l), abbr(&l)), (0, b"Nine".to_vec()), "secure: TZDIR ignored");
    assert_eq!(offset(&load_in(b"Nine", Some(&s(&out)), None)), 32_400, "plain: TZDIR honoured");
    // `load` with the process's flag: secure trusts only the system directory, which the scratch
    // directory is not; plain reads the same values.
    for secure in [true, false] {
        let l = time::load(&as_root, Some(&abs_out), None, &missing, secure).unwrap();
        assert_eq!(offset(&l), if secure { 0 } else { 32_400 }, "load secure={secure}: absolute path outside");
        let l = time::load(&as_root, Some(b"Nine"), Some(&s(&out)), &missing, secure).unwrap();
        assert_eq!(offset(&l), if secure { 0 } else { 32_400 }, "load secure={secure}: TZDIR");
    }
    let _ = std::fs::remove_dir_all(&base);
}

/// The default zone file takes the shared verdict (D-X.254, kind zone) on the file opened: a
/// file writable by group or others is no zone (UTC) and is reported once; a secure process
/// reads only root's files; `TZ=:file` owned by the real user is read. A report attempt is
/// counted as the one `sendto` the test makes fail (nothing reaches the system log).
#[test]
fn zone_file_takes_the_trust_verdict() {
    // no spec clause (TRUSTED-FILES-DESIGN F3/F8: the default zone file; D-X.254 reports).
    use niji_kernel::errno::Errno;
    use niji_kernel::testing::Faulty;
    use std::os::unix::fs::PermissionsExt;
    let d = { let d = std::env::temp_dir().join(format!("niji-zone-verdict-{}", std::process::id())); let _ = std::fs::remove_dir_all(&d); std::fs::create_dir_all(&d).unwrap(); d };
    let put = |name: &str, mode: u32| {
        let p = d.join(name);
        std::fs::write(&p, tzif(32_400, b"NST")).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(mode)).unwrap();
        z(&p)
    };
    let attempts = |tz: Option<&[u8]>, default: &[u8], secure: bool| {
        let sys = Faulty::new(CSys);
        assert!(sys.fail("sendto", Errno::EAGAIN, 0, 8));
        let l = time::load(&sys, tz, None, default, secure).unwrap();
        (offset(&l), sys.injected())
    };
    let me_is_root = std::fs::metadata(&d).unwrap().uid() == 0;
    // Control: 0644, the real user's: read, no report.
    assert_eq!(attempts(None, &put("ok", 0o644), false), (32_400, 0), "control");
    // Writable by others or by the group: UTC and one report each.
    assert_eq!(attempts(None, &put("w6", 0o666), false), (0, 1), "mode 0666");
    assert_eq!(attempts(None, &put("g2", 0o664), false), (0, 1), "mode 0664");
    // TZ=:file naming the real user's 0644 file: still accepted, nothing reported.
    let mut tz = [&b":"[..], &put("tz", 0o644)[..]].concat();
    tz.pop();
    assert_eq!(attempts(Some(&tz), b"/nonexistent\0", false), (32_400, 0), "TZ=:file");
    // A directory is no zone and is not reported (only owner and mode refusals are).
    let dir = [&b":"[..], d.as_os_str().as_encoded_bytes()].concat();
    assert_eq!(attempts(Some(&dir), b"/nonexistent\0", false), (0, 0), "TZ names a directory");
    // The real user's file is accepted with no /proc read (D-X.281): every open after the zone
    // file's own fails and would be counted.
    let sys = Faulty::new(CSys);
    assert!(sys.fail("openat", Errno::EACCES, 1, 8));
    let l = time::load(&sys, Some(&tz), None, b"/nonexistent\0", false).unwrap();
    assert_eq!((offset(&l), sys.injected()), (32_400, 0), "TZ=:file: no /proc read");
    // A secure process takes only root's files: the user's is reported and is no zone.
    let secure = attempts(None, &put("sec", 0o644), true);
    assert_eq!(secure, if me_is_root { (32_400, 0) } else { (0, 1) }, "secure process");
    // In a user namespace a host-owned system zone file (owner = the overflow ID) is accepted
    // by a process that is not secure and refused, with one report, by a secure one.
    let overflow: u32 = std::fs::read_to_string("/proc/sys/kernel/overflowuid").unwrap().trim().parse().unwrap();
    let host_owned = ["/etc/localtime\0", "/usr/share/zoneinfo/UTC\0", "/usr/share/zoneinfo/Etc/UTC\0"]
        .into_iter()
        .find(|p| std::fs::metadata(&p[..p.len() - 1]).is_ok_and(|m| m.uid() == overflow && m.mode() & 0o022 == 0));
    match host_owned {
        Some(p) if matches!(niji::time::unmapped_owner(&CSys, overflow), OwnerMap::Unmapped(_)) => {
            assert_eq!(attempts(None, p.as_bytes(), false).1, 0, "host-owned zone file, not secure");
            assert_eq!(attempts(None, p.as_bytes(), true).1, 1, "host-owned zone file, secure");
        }
        _ => eprintln!("skip: host-owned zone file case needs a user namespace and a host-owned system zone file"),
    }
    let _ = std::fs::remove_dir_all(&d);
}

/// The overflow user ID counts as an owner only when no range of this process's
/// `/proc/self/uid_map` covers it (never in the initial namespace, whose one range covers every
/// ID; yes under `unshare -r`); any other ID never does.
#[test]
fn unmapped_owner_is_the_overflow_id_only_when_uid_map_leaves_it_unmapped() {
    // no spec clause (D-X.281 overflow owner rule; user_namespaces(7) uid_map).
    let overflow: u32 = std::fs::read_to_string("/proc/sys/kernel/overflowuid").unwrap().trim().parse().unwrap();
    let map = std::fs::read_to_string("/proc/self/uid_map").unwrap();
    let covered = map.lines().any(|l| {
        let f: Vec<u64> = l.split_whitespace().map(|x| x.parse().unwrap()).collect();
        (f[0]..f[0] + f[2]).contains(&u64::from(overflow))
    });
    let got = match niji::time::unmapped_owner(&CSys, overflow) {
        OwnerMap::Unmapped(u) => Ok(u.uid()),
        other => Err(other),
    };
    assert_eq!(got, if covered { Err(OwnerMap::Mapped) } else { Ok(overflow) }, "uid_map {map:?}");
    assert_eq!(niji::time::unmapped_owner(&CSys, overflow.wrapping_add(1)), OwnerMap::Mapped);
    assert_eq!(niji::time::unmapped_owner(&CSys, 0), OwnerMap::Mapped);
}

/// A locale file the verdict refuses for owner or mode is reported once (one `sendto` attempt,
/// made to fail so nothing reaches the system log); a refusal of type or size is quiet.
#[test]
fn locale_file_refusal_is_reported_once() {
    // no spec clause (TRUSTED-FILES-DESIGN F4-F6; D-X.254, D-X.271).
    use niji_trust::trust::{Facts, Identity, Kind, Verdict};
    use niji_kernel::errno::Errno;
    use niji_kernel::testing::Faulty;
    let tries = |kind: Kind, mode: u32, uid: u32, size: i64, ino: u64| {
        let sys = Faulty::new(CSys);
        assert!(sys.fail("sendto", Errno::EAGAIN, 0, 8));
        let id = Identity { dev: 1, ino, size: 3, mtime: (4, 5), ctime: (6, 7) };
        let f = Facts { mode, uid, size, id };
        let admitted = niji::trust_report::judge_file(&sys, kind, &f, true, b"/x/locale-archive") == Verdict::Use;
        (admitted, sys.injected())
    };
    assert_eq!(tries(Kind::LocaleArchive, 0o100_666, 0, 100, 10), (false, 1), "archive 0666");
    assert_eq!(tries(Kind::LocaleFile, 0o100_644, 4242, 100, 11), (false, 1), "other owner");
    assert_eq!(tries(Kind::LocaleFile, 0o040_755, 0, 100, 12), (false, 0), "directory is quiet");
    assert_eq!(tries(Kind::LocaleFile, 0o100_644, 0, 0, 13), (false, 0), "empty is quiet");
}

/// A second refusal of the same file version in a process that is not secure costs no
/// `/proc/self/environ` read: the `LD_DEBUG` setting is asked only for a report that is new
/// (every `openat` is made to fail and counted).
#[test]
fn repeated_locale_refusal_reads_no_environ() {
    // no spec clause (D-X.271: one report per file version; no environment read rebuilt per call).
    use niji_trust::trust::{Facts, Identity, Kind, Verdict};
    use niji_kernel::errno::Errno;
    use niji_kernel::testing::Faulty;
    let sys = Faulty::new(CSys);
    assert!(sys.fail("openat", Errno::ENOENT, 0, 1000));
    let id = Identity { dev: 1, ino: 20, size: 3, mtime: (4, 5), ctime: (6, 7) };
    let f = Facts { mode: 0o100_666, uid: 0, size: 100, id };
    let judge = || niji::trust_report::judge_file(&sys, Kind::LocaleFile, &f, false, b"/x/repeat-locale");
    assert!(matches!(judge(), Verdict::Ignored(_)));
    let first = sys.injected();
    assert!(first >= 1, "the first refusal reads /proc/self/environ");
    assert!(matches!(judge(), Verdict::Ignored(_)));
    assert_eq!(sys.injected(), first, "the repeated refusal opens nothing");
}
