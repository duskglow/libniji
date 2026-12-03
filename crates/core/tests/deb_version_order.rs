//! `tools/deb/version.sh` gives the coexist packages (`niji6`, `niji6-dev`) versions that apt orders by
//! snapshot: no spec clause (release packaging; RELEASE-SNAPSHOT-1120B: snapshot-2026-11-20.2's niji6, with
//! the commit hash 3f2a84520118, sorted below 20.1's, 50abc44ed51f, because the version had no serial).
//!
//! Checks with `dpkg --compare-versions`: two serials of one day sort in serial order whatever their commit
//! hashes (both directions of hash order), a later day sorts above an earlier day's every serial, every
//! serial version sorts above the serial-less versions already published, the system flavour keeps its
//! serial, and a malformed serial is refused. A binNMU's version (the build's with a suffix such as
//! `+0yohane1`) sorts above the plain build's and below the next serial's, and `tools/deb/changelog.sh`
//! (debian/rules' reader) takes the commit and version from the snapshot's entry below binary-only entries
//! and refuses anything else above it. Needs `sh`, `dpkg`, `dpkg-parsechangelog` and `date`; without them it
//! says so and passes. `tools/deb/changelog.sh` and `debian/rules` are named here for `cargo xtask affected`.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing, missing_docs)]
#[path = "support/skip_note.rs"]
mod skip_note;

use std::path::PathBuf;
use std::process::Command;

const DAY_1115: &str = "1794744000";
const DAY_1120: &str = "1795176000";
const DAY_1121: &str = "1795262400";

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn version(flavour: &str, epoch: &str, commit: &str, serial: &str) -> String {
    let o = Command::new("sh")
        .arg(root().join("tools/deb/version.sh"))
        .args([flavour, epoch, commit])
        .env("NIJI_DEB_SERIAL", serial)
        .output()
        .unwrap();
    assert!(o.status.success(), "version.sh: {}", String::from_utf8_lossy(&o.stderr));
    String::from_utf8(o.stdout).unwrap().trim().to_string()
}

fn lt(a: &str, b: &str) {
    let ok = Command::new("dpkg").args(["--compare-versions", a, "lt", b]).status().unwrap().success();
    assert!(ok, "{a} must sort below {b}");
}

#[test]
fn same_day_snapshots_sort_by_serial_not_commit() {
    // no spec clause (release packaging; RELEASE-SNAPSHOT-1120B).
    if let Some(t) = ["sh", "dpkg", "date"].into_iter().find(|t| skip_note::missing(t)) {
        skip_note::skipped(&format!("skipped: no {t}"));
        return;
    }
    let (low, high) = ("3f2a84520118", "50abc44ed51f");
    // The later serial has the smaller hash, then the larger one.
    lt(&version("coexist", DAY_1120, high, "1"), &version("coexist", DAY_1120, low, "2"));
    lt(&version("coexist", DAY_1120, low, "1"), &version("coexist", DAY_1120, high, "2"));
    // A second digit in the serial is a number, not a string.
    lt(&version("coexist", DAY_1120, high, "9"), &version("coexist", DAY_1120, low, "10"));
    // The next day sorts above every serial of the day before.
    lt(&version("coexist", DAY_1120, high, "12"), &version("coexist", DAY_1121, low, "1"));
    assert_eq!(version("coexist", DAY_1120, "3f2a84520118ffff", "2"), "0.0~snapshot20261120.2+3f2a84520118");
}

#[test]
fn serial_versions_sort_above_published_serialless_versions() {
    // no spec clause (release packaging): apt upgrades from every snapshot published before the serial.
    if let Some(t) = ["sh", "dpkg", "date"].into_iter().find(|t| skip_note::missing(t)) {
        skip_note::skipped(&format!("skipped: no {t}"));
        return;
    }
    for published in ["0.0~snapshot20261115+aaaaaaaaaaaa", "0.0~snapshot20261120+3f2a84520118", "0.0~snapshot20261120+ffffffffffff"] {
        lt(published, &version("coexist", DAY_1120, "000000000000", "1"));
    }
    lt("0.0~snapshot20261115+ffffffffffff", &version("coexist", DAY_1115, "000000000000", "1"));
}

#[test]
fn system_flavour_keeps_its_serial_and_bad_serials_are_refused() {
    // no spec clause (release packaging; owner ruling R2 for the system version).
    if let Some(t) = ["sh", "date"].into_iter().find(|t| skip_note::missing(t)) {
        skip_note::skipped(&format!("skipped: no {t}"));
        return;
    }
    assert_eq!(version("system", DAY_1120, "3f2a84520118", "2"), "2.39+niji20261120.2-1");
    for bad in ["0", "01", "x", "1.2", "-1"] {
        let o = Command::new("sh")
            .arg(root().join("tools/deb/version.sh"))
            .args(["coexist", DAY_1120, "3f2a84520118"])
            .env("NIJI_DEB_SERIAL", bad)
            .output()
            .unwrap();
        assert!(!o.status.success(), "serial {bad:?} must be refused");
    }
}

#[test]
fn binnmu_versions_sort_above_the_plain_build_and_below_the_next_serial() {
    // no spec clause (release packaging; deb-version(5) ordering; DSC-BINNMU: a rebuild such as
    // `sbuild --append-to-version=+0yohane1` appends its suffix to every Architecture: amd64 package's version).
    if let Some(t) = ["sh", "dpkg", "date"].into_iter().find(|t| skip_note::missing(t)) {
        skip_note::skipped(&format!("skipped: no {t}"));
        return;
    }
    for flavour in ["coexist", "system"] {
        let plain = version(flavour, DAY_1120, "3f2a84520118", "2");
        for suffix in ["+0yohane1", "+b1"] {
            let binnmu = format!("{plain}{suffix}");
            lt(&plain, &binnmu);
            lt(&binnmu, &version(flavour, DAY_1120, "000000000000", "3"));
            lt(&binnmu, &version(flavour, DAY_1121, "000000000000", "1"));
        }
        lt(&format!("{plain}+0yohane1"), &format!("{plain}+0yohane2"));
    }
}

/// `tools/deb/changelog.sh` on a changelog with `entries` (newest first): its line, or None when it fails.
fn changelog_line(dir: &std::path::Path, entries: &[(&str, &str, &str)]) -> Option<String> {
    std::fs::create_dir_all(dir).unwrap();
    let mut text = String::new();
    for (i, (head, change, date)) in entries.iter().enumerate() {
        if i > 0 {
            text.push('\n');
        }
        text.push_str(&format!("{head}\n\n  * {change}\n\n -- Builder <build@example.org>  {date}\n"));
    }
    let path = dir.join("changelog");
    std::fs::write(&path, text).unwrap();
    let o = Command::new("sh").arg(root().join("tools/deb/changelog.sh")).arg(&path).output().unwrap();
    o.status.success().then(|| String::from_utf8(o.stdout).unwrap().trim_end().to_string())
}

#[test]
fn changelog_sh_reads_the_snapshot_entry_below_binary_only_entries() {
    // no spec clause (release packaging; deb-changelog(5) binary-only=yes; DSC-BINNMU: sbuild puts a
    // binary-only entry above the snapshot's, and debian/rules builds the snapshot's commit at its version).
    if let Some(t) = ["sh", "dpkg-parsechangelog"].into_iter().find(|t| skip_note::missing(t)) {
        skip_note::skipped(&format!("skipped: no {t}"));
        return;
    }
    let dir = root().join("target/deb-version-order").join(std::process::id().to_string());
    let commit = "12bd93dce0123456789abcdef0123456789abcde";
    let snap_change = format!("Snapshot 2026-12-02.2 of libniji commit {commit}.");
    let snap = ("niji (2.39+niji20261202.2-1) unstable; urgency=medium", snap_change.as_str(), "Wed, 02 Dec 2026 10:00:00 +0000");
    let bin = |v: &'static str, change: &'static str| (v, change, "Thu, 03 Dec 2026 00:00:00 +0000");
    let nmu = bin("niji (2.39+niji20261202.2-1+0yohane1) excalibur; urgency=low, binary-only=yes", "Rebuild.");
    let want = format!("{commit} 2.39+niji20261202.2-1 1796205600");
    assert_eq!(changelog_line(&dir, &[snap]).as_deref(), Some(want.as_str()), "plain");
    assert_eq!(changelog_line(&dir, &[nmu, snap]).as_deref(), Some(format!("{want} +0yohane1").as_str()), "binNMU");
    // Two binNMUs: the top one's suffix. A binary-only entry naming another commit changes no source.
    let nmu2 = bin("niji (2.39+niji20261202.2-1+0yohane2) excalibur; urgency=low, binary-only=yes", "Rebuild again.");
    assert_eq!(changelog_line(&dir, &[nmu2, nmu, snap]).as_deref(), Some(format!("{want} +0yohane2").as_str()), "two binNMUs");
    let named = bin(
        "niji (2.39+niji20261202.2-1+b1) excalibur; urgency=low, binary-only=yes",
        "Rebuild of libniji commit ffffffffffffffffffffffffffffffffffffffff.",
    );
    assert_eq!(changelog_line(&dir, &[named, snap]).as_deref(), Some(format!("{want} +b1").as_str()), "binNMU text naming a commit");
    let refused = [
        // A sourceful entry above the snapshot's (not binary-only), even with a version that extends it.
        ("sourceful", bin("niji (2.39+niji20261202.2-1+nmu1) unstable; urgency=medium", "A change.")),
        ("sourceful-2", bin("niji (2.39+niji20261202.2-2) unstable; urgency=medium", "A change.")),
        // A suffix that moves the revision, and a top version that does not extend the snapshot's.
        ("hyphen", bin("niji (2.39+niji20261202.2-1+0yo-1) excalibur; urgency=low, binary-only=yes", "Rebuild.")),
        ("unrelated", bin("niji (2.39+niji20261203.1-1+b1) excalibur; urgency=low, binary-only=yes", "Rebuild.")),
    ];
    for (what, top) in refused {
        assert_eq!(changelog_line(&dir, &[top, snap]), None, "{what}: must be refused");
    }
    let placeholder = ("niji (2.39+niji0-0) UNRELEASED; urgency=medium", "Placeholder.", "Thu, 01 Jan 1970 00:00:01 +0000");
    assert_eq!(changelog_line(&dir, &[placeholder]), None, "no commit: must be refused");
    let _ = std::fs::remove_dir_all(&dir);
}
