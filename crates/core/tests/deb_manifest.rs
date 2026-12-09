//! The Debian packages' contents as data (PKG-MANIFEST). No spec clause: release packaging.
//!
//! `tools/deb/manifest.tsv` (one row per shipped file) and `tools/deb/control.tsv` (the control
//! fields) are what `tools/deb/build.sh` installs and what the checks expect, through
//! `tools/deb/manifest.py`. The tests:
//!
//! * the tables are well formed and sorted (so two stories adding rows merge cleanly), every
//!   text source and description exists, every product a file row names is one the build
//!   writes (`target/niji`), and every product the build writes is shipped by a file row or
//!   listed in manifest.py's `UNSHIPPED`: a bad or missing row fails here, not in a package build;
//!   the charmap rows are exactly `spec/encoding/charmaps.tsv`'s; `debian/control`'s binary stanzas
//!   repeat `control.tsv`'s fields, and its Build-Depends, the workspace's `rust-version` and the
//!   pin in `rust-toolchain.toml` name one compiler;
//! * a file in a product directory that file rows read from (`charmaps/`) with no row of its own
//!   fails the lint;
//! * the coexisting flavour (niji6, niji6-dev) built from the products with `build.sh --products`
//!   is exactly the manifest (`manifest.py check coexist`: every row with its type, mode, link
//!   target, contents and strip state, nothing unlisted, the control text): the build's shared
//!   helpers and the check agree;
//! * `-lm` (issue #28): each flavour's `libm.so` is a linker script naming `libm.so.6` and
//!   `libmvec.so.1` AS_NEEDED (never a link), and with the coexist packages a vectorised loop
//!   linked with plain `-lm` needs and runs with `libmvec.so.1`, a scalar program does not need it.
//!
//! Needs `sh`, `python3`, `readelf`, `strip`, `dpkg-deb` (and `gcc`, `timeout` for the `-lm`
//! links); without them it says so and passes.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing, missing_docs)]
#[path = "support/skip_note.rs"]
mod skip_note;
#[path = "support/timeout.rs"]
mod timeout;

use std::path::PathBuf;
use std::process::Command;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The data and the code that read it, named here as paths so that `cargo xtask affected` selects
/// this test for a change to any of them.
const FILES: [&str; 10] = [
    "tools/deb/manifest.tsv",
    "tools/deb/control.tsv",
    "tools/deb/manifest.py",
    "tools/deb/build.sh",
    "tools/deb/check.sh",
    "tools/deb/check-system.sh",
    // Its binary stanzas repeat control.tsv's fields: lint checks them.
    "debian/control",
    // The toolchain pin and the declared rust-version, which lint keeps in step with Build-Depends.
    "rust-toolchain.toml",
    "Cargo.toml",
    // The charmaps libc6 ships: lint checks the manifest's charmap rows against it.
    "spec/encoding/charmaps.tsv",
];

/// The `-lm` development file (issue #28): both flavours' linker scripts and the programs linked
/// against them, named so that `cargo xtask affected` selects these tests for a change to any.
const LIBM_SO: [&str; 4] = ["tools/deb/coexist/libm-so.ld", "tools/deb/system/libm-so.ld", "tools/deb/smoke/mvec.c", "tools/deb/smoke/nomvec.c"];

fn lint(products: &std::path::Path) -> (bool, String) {
    let o = Command::new("python3").arg(root().join(FILES[2])).arg("lint").arg("--products").arg(products).output().unwrap();
    (o.status.success(), format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)))
}

/// A copy of the files `manifest.py` reads in `dir`, with one of them rewritten (`path`, `from` -> `to`, once).
fn drifted(dir: &std::path::Path, path: &str, from: &str, to: &str) {
    let _ = std::fs::remove_dir_all(dir);
    for p in ["tools/deb", "debian", "spec/encoding"] {
        std::fs::create_dir_all(dir.join(p).parent().unwrap()).unwrap();
        assert!(Command::new("cp").arg("-a").arg(root().join(p)).arg(dir.join(p)).status().unwrap().success(), "copy {p}");
    }
    for p in ["Cargo.toml", "rust-toolchain.toml"] {
        std::fs::copy(root().join(p), dir.join(p)).unwrap();
    }
    let text = std::fs::read_to_string(dir.join(path)).unwrap();
    assert_eq!(text.matches(from).count(), 1, "{path}: {from:?} once");
    std::fs::write(dir.join(path), text.replacen(from, to, 1)).unwrap();
}

/// `manifest.py lint` on a copy of the files it reads, after one of them was rewritten (`drifted`).
fn lint_drifted(dir: &std::path::Path, path: &str, from: &str, to: &str) -> (bool, String) {
    drifted(dir, path, from, to);
    let o = Command::new("python3").arg(dir.join("tools/deb/manifest.py")).arg("lint").output().unwrap();
    (o.status.success(), format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)))
}

/// `manifest.py control system PKG` (the copy in `dir`) of source version 2.39+niji20261202.2-1 with the
/// binNMU suffix `binnmu`: (Version, the Source, relation and Provides lines).
fn control_fields(dir: &std::path::Path, pkg: &str, binnmu: &str) -> (String, Vec<String>) {
    let o = Command::new("python3")
        .arg(dir.join("tools/deb/manifest.py"))
        .args(["control", "system", pkg, "--version", "2.39+niji20261202.2-1", "--abi", "2.39", "--maint", "M"])
        .args(["--installed-size", "1", "--provides", "p", "--binnmu", binnmu])
        .output()
        .unwrap();
    assert!(o.status.success(), "manifest.py control {pkg}: {}", String::from_utf8_lossy(&o.stderr));
    let text = String::from_utf8(o.stdout).unwrap();
    let version = text.lines().find_map(|l| l.strip_prefix("Version: ")).unwrap_or_default().to_string();
    let rels = text.lines().filter(|l| ["Source:", "Depends:", "Recommends:", "Provides:"].iter().any(|f| l.starts_with(f))).map(str::to_string).collect();
    (version, rels)
}

#[test]
fn binnmu_control_versions_and_relations_follow_each_packages_architecture() {
    // no spec clause (packaging; DSC-BINNMU, deb-control(5), deb-changelog(5) binary-only): a binNMU rebuilds
    // the Architecture: amd64 packages only, so their versions and the `(= ...)` relations among them carry
    // the suffix, while an Architecture: all package (locales, libc-l10n) and every relation on one keep the
    // source version. control.tsv has no relation on locales or libc-l10n yet: the copy adds one to libc6.
    // DSC-SOURCE-VERSION (Debian Policy 5.6.1): a package whose version is not the source's names the source
    // version in Source, so an archive can match it to the .dsc; one whose version is the source's does not.
    if tools_missing(&["python3", "cp"]) {
        return;
    }
    let dir = root().join("target/deb-manifest-binnmu").join(std::process::id().to_string());
    let row = "libc6\tRecommends\tlocales (= $version), libc-l10n (= $version) | libc6-dbg (= $version)\n";
    drifted(&dir, "tools/deb/control.tsv", "libc6\tProvides\t$provides\n", &format!("libc6\tProvides\t$provides\n{row}"));
    let (src, bin) = ("2.39+niji20261202.2-1", "2.39+niji20261202.2-1+0yohane1");
    let (v, rels) = control_fields(&dir, "libc6", "+0yohane1");
    assert_eq!(v, bin, "libc6's version");
    let want = format!("Recommends: locales (= {src}), libc-l10n (= {src}) | libc6-dbg (= {bin})");
    assert!(rels.contains(&want), "libc6: {rels:?}, not {want:?}");
    assert!(rels.contains(&format!("Source: niji ({src})")), "libc6: {rels:?}");
    for pkg in ["locales", "libc-l10n"] {
        let (v, rels) = control_fields(&dir, pkg, "+0yohane1");
        assert_eq!(v, src, "{pkg} (Architecture: all) keeps the source version");
        assert!(rels.contains(&"Source: niji".to_string()), "{pkg}: {rels:?}");
    }
    let (v, rels) = control_fields(&dir, "libc6-dev", "+0yohane1");
    assert_eq!(v, bin, "libc6-dev's version");
    let want = [
        format!("Source: niji ({src})"),
        format!("Depends: libc6 (= {bin}), libc-dev-bin (= {bin}), linux-libc-dev, libcrypt-dev, rpcsvc-proto"),
        format!("Provides: libc-dev (= {bin})"),
    ];
    assert_eq!(rels, want, "libc6-dev's relations");
    for pkg in ["libc-bin", "libc-dev-bin", "libc6-dbg"] {
        let (v, rels) = control_fields(&dir, pkg, "+0yohane1");
        assert_eq!(v, bin, "{pkg}'s version");
        assert!(rels.contains(&format!("Depends: libc6 (= {bin})")), "{pkg}: {rels:?}");
        assert!(rels.contains(&format!("Source: niji ({src})")), "{pkg}: {rels:?}");
    }
    // A plain build: one version everywhere.
    let (v, rels) = control_fields(&dir, "libc6", "");
    assert_eq!((v.as_str(), rels.iter().any(|r| r == &format!("Recommends: locales (= {src}), libc-l10n (= {src}) | libc6-dbg (= {src})"))), (src, true), "plain: {rels:?}");
    assert!(rels.contains(&"Source: niji".to_string()), "plain libc6: {rels:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn debian_control_or_compiler_drift_fails_lint() {
    // no spec clause (packaging: debian/control repeats control.tsv; Build-Depends names the declared minimum compiler).
    if tools_missing(&["python3", "cp"]) {
        return;
    }
    let dir = root().join("target/deb-manifest-drift").join(std::process::id().to_string());
    let (ok, out) = lint_drifted(&dir, "Cargo.toml", "rust-version = \"1.95.0\"", "rust-version = \"1.95.0\"");
    assert!(ok, "lint fails on an unchanged copy:\n{out}");
    let cases = [
        ("debian/control", "Priority: required", "Priority: optional", "libc-bin has"),
        ("debian/control", "Package: niji6-dev\n", "Package: niji7-dev\n", "binary stanzas"),
        ("debian/control", "Description: libniji C library: shared libraries", "Description: shared libraries", "synopsis"),
        ("debian/control", "Package: libc6\n", "Package: libc6\nDepends: x\n", "libc6 has Depends"),
        ("debian/control", "rustc (>= 1.95.0)", "rustc (>= 1.85)", "no rustc"),
        // rust-version moves without Build-Depends, is not an exact release, or is newer than the pin.
        ("Cargo.toml", "rust-version = \"1.95.0\"", "rust-version = \"1.96.1\"", "no cargo (>= 1.96.1)"),
        ("Cargo.toml", "rust-version = \"1.95.0\"", "rust-version = \"1.95\"", "exact release"),
        ("Cargo.toml", "rust-version = \"1.95.0\"", "rust-version = \"1.100.0\"", "newer than"),
    ];
    for (path, from, to, want) in cases {
        let (ok, out) = lint_drifted(&dir, path, from, to);
        assert!(!ok && out.contains(want), "{path}: {from:?} -> {to:?} gives no lint failure naming {want:?}:\n{out}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

fn tools_missing(tools: &[&str]) -> bool {
    if let Some(t) = tools.iter().find(|t| skip_note::missing(t)) {
        skip_note::skipped(&format!("skipped: no {t}"));
        return true;
    }
    false
}

fn products() -> PathBuf {
    let p = root().join("target/niji");
    assert!(p.join("libc.so.6").exists(), "the products are missing: run `cargo xtask so`");
    p
}

#[test]
fn tables_are_sorted_well_formed_and_name_built_products() {
    // no spec clause (packaging; PKG-MANIFEST).
    if tools_missing(&["python3"]) {
        return;
    }
    for f in FILES {
        assert!(root().join(f).is_file(), "{f} is missing");
    }
    let (ok, out) = lint(&products());
    assert!(ok, "manifest lint failed:\n{out}");
    assert!(out.starts_with("manifest: OK"), "manifest lint printed: {out}");
}

#[test]
fn check_system_fails_a_package_set_on_the_loader_prefix_verdict() {
    // no spec clause (packaging; ruling #9436): section 2 of check-system.sh fails the system packages when
    // tools/deb/loader-prefix.sh rejects their loader (its own cases: xtask/tests/deb_loader_prefix.rs).
    let text = std::fs::read_to_string(root().join("tools/deb/check-system.sh")).expect("read check-system.sh");
    let call = text.lines().map(str::trim).any(|l| {
        l.starts_with("why=$(sh \"$here/loader-prefix.sh\" \"$lib/ld-linux-x86-64.so.2\")") && l.ends_with("|| fail \"$why\"")
    });
    assert!(call, "check-system.sh does not fail the package set on loader-prefix.sh's verdict for its loader");
}

#[test]
fn a_package_that_ships_programs_lists_them_in_its_description() {
    // no spec clause (packaging; PKG-COEXIST-SERIAL): a description naming programs by hand went stale
    // (libc-bin shipped locale and localedef while its text said otherwise); `$programs` is filled from
    // the manifest's usr/bin and usr/sbin file rows, so it cannot.
    let manifest = std::fs::read_to_string(root().join("tools/deb/manifest.tsv")).unwrap();
    let mut with_programs = std::collections::BTreeSet::new();
    for line in manifest.lines().filter(|l| !l.starts_with('#')) {
        let f: Vec<&str> = line.split('\t').collect();
        // The system flavour's packages (niji6-dev's description is prose about its two wrappers).
        if f.len() >= 4 && f[0] == "system" && f[3] == "file" && (f[2].starts_with("usr/bin/") || f[2].starts_with("usr/sbin/")) {
            with_programs.insert(f[1].to_string());
        }
    }
    assert!(with_programs.contains("libc-bin"), "the manifest has no programs for libc-bin");
    for pkg in &with_programs {
        let text = std::fs::read_to_string(root().join("tools/deb/description").join(pkg)).unwrap();
        assert!(text.contains("$programs"), "tools/deb/description/{pkg} ships programs but does not name them with $programs");
    }
}

// FS-ORDER: each listed entry is linked into the fixture once; the order of the links is never observed.
#[test]
fn an_unshipped_file_in_a_shipped_product_directory_fails_lint() {
    // no spec clause (packaging; PKG-MANIFEST-4): lint --products also looks inside each product
    // directory a file row reads from (charmaps/), so a file the build adds there without a row
    // cannot be left out of the packages unnoticed. The fixture is the real products (linked) plus
    // one extra regular file in charmaps/.
    if tools_missing(&["python3"]) {
        return;
    }
    let src = products();
    let dir = root().join("target/deb-manifest-dirs").join(std::process::id().to_string());
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("charmaps")).unwrap();
    for e in std::fs::read_dir(&src).unwrap() {
        let e = e.unwrap();
        if e.file_name() != "charmaps" {
            std::os::unix::fs::symlink(e.path(), dir.join(e.file_name())).unwrap();
        }
    }
    for e in std::fs::read_dir(src.join("charmaps")).expect("the products have no charmaps/ (cargo xtask so writes it)") {
        let e = e.unwrap();
        std::os::unix::fs::symlink(e.path(), dir.join("charmaps").join(e.file_name())).unwrap();
    }
    std::fs::write(dir.join("charmaps/NOT-A-ROW"), "<code_set_name> NOT-A-ROW\n").unwrap();
    let (ok, out) = lint(&dir);
    let fails: Vec<&str> = out.lines().filter(|l| l.contains("FAIL")).collect();
    assert!(
        !ok && fails.len() == 1 && fails[0].contains("product charmaps/NOT-A-ROW is in"),
        "lint should refuse exactly the unshipped charmaps/NOT-A-ROW:\n{out}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// The source package's version of the coexist builds below (tools/deb/source.sh: the system flavour's
/// version of the same date and serial).
const COEXIST_SOURCE: &str = "2.39+niji19700101.1-1";

/// The coexisting flavour's packages built from `products` with `build.sh --products` into `work`;
/// returns the directory holding the `.deb` files.
fn build_coexist(products: &std::path::Path, work: &std::path::Path) -> PathBuf {
    build_coexist_binnmu(products, work, "")
}

/// `build_coexist` with the binNMU suffix `binnmu` (NIJI_DEB_BINNMU; empty: a plain build).
fn build_coexist_binnmu(products: &std::path::Path, work: &std::path::Path, binnmu: &str) -> PathBuf {
    let _ = std::fs::remove_dir_all(work);
    let out = work.join("out");
    let o = Command::new("sh")
        .env("NIJI_DEB_BINNMU", binnmu)
        .arg(root().join(FILES[3]))
        .args(["--version", "0.0~snapshot19700101.1+000000000000", "--source-version", COEXIST_SOURCE])
        .arg("--products")
        .arg(products)
        .arg("--work")
        .arg(work.join("work"))
        .arg("--out")
        .arg(&out)
        .output()
        .unwrap();
    assert!(o.status.success(), "build.sh --products failed: {}", String::from_utf8_lossy(&o.stderr));
    out
}

#[test]
fn coexist_packages_are_the_manifest() {
    // no spec clause (packaging; PKG-MANIFEST).
    if tools_missing(&["sh", "python3", "readelf", "strip", "dpkg-deb"]) {
        return;
    }
    let work = root().join("target/deb-manifest").join(std::process::id().to_string());
    let out = build_coexist(&products(), &work);
    let check = |dir: &std::path::Path, binnmu: &str| {
        let mut c = Command::new("python3");
        c.arg(root().join(FILES[2])).args(["check", "coexist"]).arg(dir);
        if !binnmu.is_empty() {
            c.args(["--binnmu", binnmu]);
        }
        let o = c.output().unwrap();
        (o.status.success(), format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)))
    };
    let (ok, report) = check(&out, "");
    assert!(ok && report.is_empty(), "the packages differ from the manifest:\n{report}");
    // DSC-BINNMU (deb-changelog(5) binary-only): the same packages as a binNMU carry the suffix in their
    // versions, file names and `(= ...)` relations, and pass the check that is told the suffix.
    let nmu_work = work.join("binnmu");
    let nmu = build_coexist_binnmu(&products(), &nmu_work, "+0yohane1");
    let v = "0.0~snapshot19700101.1+000000000000+0yohane1";
    for p in ["niji6", "niji6-dev"] {
        assert!(nmu.join(format!("{p}_{v}_amd64.deb")).exists(), "{p}_{v}_amd64.deb was not written");
    }
    let (ok, report) = check(&nmu, "+0yohane1");
    assert!(ok && report.is_empty(), "the binNMU packages differ from the manifest:\n{report}");
    // Wrong or missing suffixes, and two source versions in one set, fail the check.
    for (dir, binnmu, want) in [(&nmu, "+0yohane2", "lacks the binNMU suffix"), (&out, "+0yohane1", "lacks the binNMU suffix")] {
        let (ok, report) = check(dir, binnmu);
        assert!(!ok && report.contains(want), "{} --binnmu {binnmu}: no failure naming {want:?}:\n{report}", dir.display());
    }
    let mixed = work.join("mixed");
    std::fs::create_dir_all(&mixed).unwrap();
    std::fs::copy(out.join("niji6_0.0~snapshot19700101.1+000000000000_amd64.deb"), mixed.join("niji6.deb")).unwrap();
    std::fs::copy(nmu.join(format!("niji6-dev_{v}_amd64.deb")), mixed.join("niji6-dev.deb")).unwrap();
    let (ok, report) = check(&mixed, "");
    assert!(!ok && report.contains("more than one source version"), "a plain niji6 with a binNMU niji6-dev passes:\n{report}");
    // DSC-SOURCE-VERSION (Debian Policy 5.6.1): niji6's version is never the source's, so its Source names the
    // source version, plain or binNMU; a Source without it, or of another snapshot, fails the check.
    for (dir, want) in [(&out, "0.0~snapshot19700101.1+000000000000"), (&nmu, v)] {
        let deb = dir.join(format!("niji6_{want}_amd64.deb"));
        let o = Command::new("dpkg-deb").arg("-f").arg(&deb).args(["Source", "Version"]).output().unwrap();
        let got = String::from_utf8_lossy(&o.stdout).to_string();
        assert_eq!(got, format!("Source: niji ({COEXIST_SOURCE})\nVersion: {want}\n"), "{}", deb.display());
    }
    for (bad, want) in [("niji", "Source is 'niji'"), ("niji (2.39+niji19700102.1-1)", "Source is 'niji (2.39+niji19700102.1-1)'")] {
        let set = work.join("bad-source");
        let _ = std::fs::remove_dir_all(&set);
        std::fs::create_dir_all(&set).unwrap();
        std::fs::copy(out.join("niji6-dev_0.0~snapshot19700101.1+000000000000_amd64.deb"), set.join("niji6-dev.deb")).unwrap();
        let tree = work.join("bad-source-tree");
        let _ = std::fs::remove_dir_all(&tree);
        let ok = Command::new("dpkg-deb").arg("-R").arg(out.join("niji6_0.0~snapshot19700101.1+000000000000_amd64.deb")).arg(&tree).status().unwrap();
        assert!(ok.success(), "dpkg-deb -R niji6");
        let control = tree.join("DEBIAN/control");
        let text = std::fs::read_to_string(&control).unwrap();
        let from = format!("Source: niji ({COEXIST_SOURCE})\n");
        assert!(text.contains(&from), "niji6's control has no {from:?}");
        std::fs::write(&control, text.replace(&from, &format!("Source: {bad}\n"))).unwrap();
        let ok = Command::new("dpkg-deb").args(["--root-owner-group", "-b"]).arg(&tree).arg(set.join("niji6.deb")).output().unwrap();
        assert!(ok.status.success(), "dpkg-deb -b: {}", String::from_utf8_lossy(&ok.stderr));
        let (ok, report) = check(&set, "");
        assert!(!ok && report.contains(want), "niji6 with Source: {bad} passes or fails otherwise:\n{report}");
    }
    let _ = std::fs::remove_dir_all(&work);
}

/// A linker script's commands: the text after its last comment, whitespace collapsed.
fn script_commands(text: &str) -> String {
    text.rsplit("*/").next().unwrap_or("").split_whitespace().collect::<Vec<_>>().join(" ")
}

#[test]
fn libm_so_is_a_script_adding_libmvec_as_needed_in_both_flavours() {
    // no spec clause (packaging; issue #28; GNU ld manual, "File Commands": GROUP, AS_NEEDED). A
    // link libm.so -> libm.so.6 leaves a vectorised loop's _ZGV* calls undefined with plain -lm.
    // Every manifest row for a libm.so is a text row (never a link) whose source is one of the two
    // scripts, one row per flavour, and the two scripts give the linker the same commands: the
    // coexist one is linked and run below, so the system one (built only at a snapshot, proved by
    // tools/deb/check-system.sh and root-system.sh) cannot drift from it in the gate.
    let manifest = std::fs::read_to_string(root().join(FILES[0])).unwrap();
    let rows: Vec<Vec<&str>> =
        manifest.lines().filter(|l| !l.starts_with('#')).map(|l| l.split('\t').collect::<Vec<_>>()).filter(|f| f.len() > 4 && f[2].ends_with("/libm.so")).collect();
    let got: Vec<String> = rows.iter().map(|f| format!("{} {} {} {}", f[0], f[2], f[3], f[4])).collect();
    assert_eq!(
        got,
        [
            "coexist usr/lib/niji/usr/lib/x86_64-linux-gnu/libm.so text coexist/libm-so.ld",
            "system usr/lib/x86_64-linux-gnu/libm.so text system/libm-so.ld",
        ],
        "the manifest's libm.so rows (a link cannot add libmvec.so.1)"
    );
    let coexist = script_commands(&std::fs::read_to_string(root().join(LIBM_SO[0])).unwrap());
    let system = script_commands(&std::fs::read_to_string(root().join(LIBM_SO[1])).unwrap());
    assert_eq!(coexist, system, "the two flavours' libm.so scripts differ in their commands");
    assert_eq!(
        coexist,
        "OUTPUT_FORMAT(elf64-x86-64) GROUP ( /lib/x86_64-linux-gnu/libm.so.6 AS_NEEDED ( /lib/x86_64-linux-gnu/libmvec.so.1 ) )",
        "libm.so's commands"
    );
}

/// The dynamic sections' NEEDED names of `exe`, in order.
fn needed(exe: &std::path::Path) -> Vec<String> {
    let o = Command::new("readelf").arg("-dW").arg(exe).output().unwrap();
    String::from_utf8_lossy(&o.stdout)
        .lines()
        .filter(|l| l.contains("(NEEDED)"))
        .filter_map(|l| l.split('[').nth(1).map(|s| s.trim_end_matches(']').to_string()))
        .collect()
}

#[test]
fn coexist_lm_brings_in_libmvec_only_for_a_vector_call() {
    // no spec clause (packaging; issue #28). With the coexist packages unpacked as a sysroot and
    // niji-gcc: the issue's program, built -O3 -ffast-math and linked with plain -lm, needs
    // libmvec.so.1 and prints 0.8415 through the packaged loader; a program with one scalar call,
    // linked -lm under --no-as-needed, needs libm.so.6 and not libmvec.so.1.
    if tools_missing(&["sh", "python3", "readelf", "strip", "dpkg-deb", "gcc", "timeout"]) {
        return;
    }
    let mvec_src = root().join(LIBM_SO[2]);
    // The vector call exists only where the compiler's headers declare sinf's simd variants.
    let o = Command::new("gcc").args(["-O3", "-ffast-math", "-S", "-o", "-"]).arg(&mvec_src).output().unwrap();
    assert!(o.status.success(), "gcc -S mvec.c: {}", String::from_utf8_lossy(&o.stderr));
    if !String::from_utf8_lossy(&o.stdout).contains("_ZGVbN4v_sinf") {
        skip_note::skipped("skipped: gcc -O3 -ffast-math emits no _ZGVbN4v_sinf call here (its headers declare no simd variant of sinf)");
        return;
    }
    let work = root().join("target/deb-libm-so").join(std::process::id().to_string());
    let out = build_coexist(&products(), &work);
    let sysroot_parent = work.join("root");
    let mut debs: Vec<PathBuf> = std::fs::read_dir(&out).unwrap().map(|e| e.unwrap().path()).filter(|p| p.extension().is_some_and(|e| e == "deb")).collect();
    debs.sort();
    assert!(!debs.is_empty(), "build.sh wrote no .deb into {}", out.display());
    for deb in &debs {
        let o = Command::new("dpkg-deb").arg("-x").arg(deb).arg(&sysroot_parent).output().unwrap();
        assert!(o.status.success(), "dpkg-deb -x {}: {}", deb.display(), String::from_utf8_lossy(&o.stderr));
    }
    let sysroot = sysroot_parent.join("usr/lib/niji");
    let lib = sysroot.join("usr/lib/x86_64-linux-gnu");
    let script = lib.join("libm.so");
    assert!(std::fs::symlink_metadata(&script).unwrap().file_type().is_file(), "{} is not a regular file", script.display());
    let cc = sysroot_parent.join("usr/bin/niji-gcc");
    let loader = lib.join("ld-linux-x86-64.so.2");
    // build(src, exe, extra link options): links with niji-gcc against the unpacked sysroot.
    let build = |src: &std::path::Path, exe: &std::path::Path, link: &[&str]| {
        let o = Command::new(&cc).env("NIJI_SYSROOT", &sysroot).args(["-O3", "-ffast-math"]).arg(src).args(link).arg("-o").arg(exe).output().unwrap();
        assert!(o.status.success(), "niji-gcc {} {link:?} does not link:\n{}", src.display(), String::from_utf8_lossy(&o.stderr));
    };
    // run(exe): its standard output, started by the packaged loader with the packaged libraries.
    // `env` inside the watchdog sets LD_LIBRARY_PATH, so the host's `timeout` never loads them.
    let run = |exe: &std::path::Path| {
        let mut path = std::ffi::OsString::from("LD_LIBRARY_PATH=");
        path.push(&lib);
        let o = Command::new("timeout").arg(timeout::secs(60)).arg("env").arg(path).arg(&loader).arg(exe).output().unwrap();
        assert!(o.status.success(), "{} exits {:?}: {}", exe.display(), o.status, String::from_utf8_lossy(&o.stderr));
        String::from_utf8_lossy(&o.stdout).into_owned()
    };
    let mvec = work.join("mvec");
    build(&mvec_src, &mvec, &["-lm"]);
    let n = needed(&mvec);
    assert!(n.iter().any(|s| s == "libmvec.so.1"), "mvec (-lm) needs {n:?}, without libmvec.so.1");
    assert_eq!(run(&mvec), "0.8415\n", "mvec's output");
    let nomvec = work.join("nomvec");
    build(&root().join(LIBM_SO[3]), &nomvec, &["-Wl,--no-as-needed", "-lm"]);
    let n = needed(&nomvec);
    assert!(n.iter().any(|s| s == "libm.so.6") && !n.iter().any(|s| s == "libmvec.so.1"), "nomvec (--no-as-needed -lm) needs {n:?}: want libm.so.6 and not libmvec.so.1");
    assert_eq!(run(&nomvec), "nomvec: sin(1) 0.8415\n", "nomvec's output");
    let _ = std::fs::remove_dir_all(&work);
}

#[test]
fn coexist_niji_gcc_threads_unwind_with_the_programs_own_unwinder() {
    // s22_1_c_2, s22_3_c_4 (D-22.19, D-22.24): with the coexist packages unpacked as a sysroot, a
    // program niji-g++ links (libstdc++ and the unwinder static, no libgcc_s.so.1) whose threads
    // call pthread_exit or are cancelled runs every destructor and enters `catch
    // (abi::__forced_unwind &)` (which rethrows) through the unwinder it links: its output is the
    // output of the same source built with g++'s defaults on the reference. So for niji-gcc's C
    // builds with `-fexceptions` cleanups, also with jump-buffer handlers between them (the
    // unwind continues after each buffer). A plain C program links no unwinder for it.
    if tools_missing(&["sh", "python3", "readelf", "nm", "strip", "dpkg-deb", "gcc", "g++", "timeout"]) {
        return;
    }
    let work = root().join("target/deb-gxx-unwind").join(std::process::id().to_string());
    let out = build_coexist(&products(), &work);
    let sysroot_parent = work.join("root");
    let mut debs: Vec<PathBuf> = std::fs::read_dir(&out).unwrap().map(|e| e.unwrap().path()).filter(|p| p.extension().is_some_and(|e| e == "deb")).collect();
    debs.sort();
    for deb in &debs {
        let o = Command::new("dpkg-deb").arg("-x").arg(deb).arg(&sysroot_parent).output().unwrap();
        assert!(o.status.success(), "dpkg-deb -x {}: {}", deb.display(), String::from_utf8_lossy(&o.stderr));
    }
    let sysroot = sysroot_parent.join("usr/lib/niji");
    let lib = sysroot.join("usr/lib/x86_64-linux-gnu");
    let loader = lib.join("ld-linux-x86-64.so.2");
    let oracle = root().join("crates/core/tests/oracle");
    // run(exe, niji): status, stdout and stderr; on libniji, started by the packaged loader with
    // the packaged libraries (`env` inside the watchdog sets LD_LIBRARY_PATH).
    let run = |exe: &std::path::Path, niji: bool| {
        let mut c = Command::new("timeout");
        c.arg(timeout::secs(60));
        if niji {
            let mut path = std::ffi::OsString::from("LD_LIBRARY_PATH=");
            path.push(&lib);
            c.arg("env").arg(path).arg(&loader);
        }
        let o = c.arg(exe).output().unwrap();
        (o.status, String::from_utf8_lossy(&o.stdout).into_owned(), String::from_utf8_lossy(&o.stderr).into_owned())
    };
    let defines = |exe: &std::path::Path, sym: &str| {
        let o = Command::new("nm").arg("--defined-only").arg(exe).output().unwrap();
        String::from_utf8_lossy(&o.stdout).lines().any(|l| l.split_whitespace().last() == Some(sym))
    };
    for (name, driver, compiler, src, flags) in [
        ("cxx", "niji-g++", "g++", "forced_unwind.cc", &["-std=c++17"][..]),
        ("fexceptions", "niji-gcc", "gcc", "forced_unwind.c", &["-fexceptions"][..]),
        ("buffers", "niji-gcc", "gcc", "forced_unwind.c", &["-fexceptions", "-U__EXCEPTIONS", "-fno-inline"][..]),
    ] {
        let reference = work.join(format!("{name}.ref"));
        let o = Command::new(compiler).args(["-O1", "-pthread"]).args(flags).arg(oracle.join(src)).arg("-o").arg(&reference).output().unwrap();
        assert!(o.status.success(), "{compiler} {src} {flags:?}: {}", String::from_utf8_lossy(&o.stderr));
        let exe = work.join(format!("{name}.niji"));
        let o = Command::new(sysroot_parent.join("usr/bin").join(driver)).env("NIJI_SYSROOT", &sysroot).args(["-O1", "-pthread"]).args(flags).arg(oracle.join(src)).arg("-o").arg(&exe).output().unwrap();
        assert!(o.status.success(), "{driver} {src} {flags:?}: {}", String::from_utf8_lossy(&o.stderr));
        let n = needed(&exe);
        assert!(!n.iter().any(|s| s.starts_with("libgcc_s")) && defines(&exe, "_Unwind_ForcedUnwind"), "{name}: {driver} links the unwinder statically (DT_NEEDED {n:?})");
        let (rs, want, _) = run(&reference, false);
        assert!(rs.success(), "{name}: the reference exits {rs:?}");
        let (s, got, err) = run(&exe, true);
        assert!(s.success(), "{name}: {driver}'s build exits {s:?}\nstdout:\n{got}\nstderr:\n{err}");
        assert_eq!(got, want, "{name}: {driver}'s build differs from the reference (g++/gcc defaults)");
    }
    let plain = work.join("plain.niji");
    let o = Command::new(sysroot_parent.join("usr/bin/niji-gcc")).env("NIJI_SYSROOT", &sysroot).args(["-O1", "-pthread"]).arg(oracle.join("forced_unwind.c")).arg("-o").arg(&plain).output().unwrap();
    assert!(o.status.success(), "niji-gcc forced_unwind.c: {}", String::from_utf8_lossy(&o.stderr));
    assert!(defines(&plain, "__niji_program_unwinder") && !defines(&plain, "_Unwind_ForcedUnwind"), "plain C: the entry is linked, the unwinder is not");
    let _ = std::fs::remove_dir_all(&work);
}
