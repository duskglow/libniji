// Specified from glibc-functional-spec.md §31 (116 clauses: all specified).
// Specify a test by replacing its stub with a real #[test] fn of the SAME NAME (see crates/spectest).
// Once a file contains specified tests, `cargo xtask stubs` stops rewriting it and only checks coverage.

//! Clause tests for spec §31 (116 clauses): the shipped utilities (`ldconfig`, `ldd`, `getent`,
//! `getconf`, `iconv`, `locale`, `localedef`, `zic`, `zdump`, `tzselect`, `gencat`, `pldd`) and
//! their Debian packaging manifest (`tools/deb/manifest.tsv`, `tools/deb/control.tsv`).
#![no_builtins] // calls to libc names (strlen, memcpy) reach libniji's export, not LLVM's folding
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    missing_docs
)]

#[path = "support/scratch.rs"]
mod scratch;

use std::io::Write;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::OnceLock;

use scratch::Scratch;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn niji_bin(name: &str) -> PathBuf {
    let p = root().join("target/niji").join(name);
    assert!(p.exists(), "target/niji/{name} is missing: run `cargo xtask so`");
    p
}

fn test_bin(name: &str) -> PathBuf {
    let p = root().join("target/niji-test").join(name);
    assert!(p.exists(), "target/niji-test/{name} is missing: run `cargo xtask so`");
    p
}

/// The runnable path for each shipped utility: static binaries come from `target/niji`,
/// dynamically linked utilities and `ldd` use `target/niji-test` so they run on this tree's
/// `target/niji/ld-linux-x86-64.so.2` and `target/niji/libc.so.6`.
fn util(name: &str) -> PathBuf {
    match name {
        "ldconfig" | "localedef" | "getconf" => niji_bin(name),
        _ => test_bin(name),
    }
}

fn run(bin: &Path, args: &[&str]) -> Output {
    Command::new(bin).args(args).output().unwrap()
}

fn run_stdin(bin: &Path, args: &[&str], input: &[u8]) -> Output {
    let mut child = Command::new(bin)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    if let Some(mut sin) = child.stdin.take() {
        let _ = sin.write_all(input);
    }
    child.wait_with_output().unwrap()
}

fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

fn manifest_text() -> &'static str {
    static TEXT: OnceLock<String> = OnceLock::new();
    TEXT.get_or_init(|| std::fs::read_to_string(root().join("tools/deb/manifest.tsv")).unwrap())
}

fn control_text() -> &'static str {
    static TEXT: OnceLock<String> = OnceLock::new();
    TEXT.get_or_init(|| std::fs::read_to_string(root().join("tools/deb/control.tsv")).unwrap())
}

fn manifest_row(flavour: &str, pkg: &str, path: &str) -> Option<Vec<&'static str>> {
    manifest_text()
        .lines()
        .filter(|l| !l.starts_with('#') && !l.is_empty())
        .map(|l| l.split('\t').collect::<Vec<_>>())
        .find(|f| f.len() >= 7 && f[0] == flavour && f[1] == pkg && f[2] == path)
}

/// Compile a tiny x86-64 shared object (no libc dependency) with optional `DT_SONAME` and return its bytes.
fn build_so_bytes(soname: Option<&str>) -> Vec<u8> {
    let dir = Scratch::dir("s31_so");
    let src = dir.join("lib.c");
    let out = dir.join("lib.so");
    std::fs::write(&src, "int niji_s31_sym(void) { return 42; }\n").unwrap();
    let mut cmd = Command::new("cc");
    cmd.args(["-shared", "-fPIC", "-nostdlib"]).arg(&src);
    if let Some(sn) = soname {
        cmd.arg(format!("-Wl,-soname,{sn}"));
    }
    let o = cmd.arg("-o").arg(&out).output().unwrap();
    assert!(o.status.success(), "cc -shared failed: {}", stderr(&o));
    std::fs::read(&out).unwrap()
}

fn sample_so_foo() -> &'static [u8] {
    static B: OnceLock<Vec<u8>> = OnceLock::new();
    B.get_or_init(|| build_so_bytes(Some("libfoo.so.1")))
}

fn sample_so_bar() -> &'static [u8] {
    static B: OnceLock<Vec<u8>> = OnceLock::new();
    B.get_or_init(|| build_so_bytes(Some("libbar.so.2")))
}

fn sample_so_nosoname() -> &'static [u8] {
    static B: OnceLock<Vec<u8>> = OnceLock::new();
    B.get_or_init(|| build_so_bytes(None))
}

/// Minimal ASCII charmap (`MINI`) for self-contained `localedef` tests.
fn mini_charmap() -> Vec<u8> {
    let mut s = String::from("<code_set_name> MINI\n<mb_cur_max> 1\n<mb_cur_min> 1\nCHARMAP\n");
    for c in 0..128u32 {
        s.push_str(&format!("<U{c:04X}> /x{c:02x}\n"));
    }
    s.push_str("END CHARMAP\n");
    s.into_bytes()
}

const MINI_LOCALE: &str = "\
LC_NUMERIC
decimal_point \"<U002C>\"
thousands_sep \"\"
grouping -1
END LC_NUMERIC
LC_MESSAGES
yesexpr \"<U005E><U0079>\"
noexpr \"<U005E><U006E>\"
yesstr \"<U0079>\"
nostr \"<U006E>\"
END LC_MESSAGES
";

const SAMPLE_ZIC: &str = "\
Rule\tTestR\t2020\tmax\t-\tMar\tlastSun\t1:00u\t1:00\tS
Rule\tTestR\t2020\tmax\t-\tOct\tlastSun\t1:00u\t0\t-
Zone\tTest/Zone\t0:00\tTestR\tTZ%sT
Link\tTest/Zone\tTest/Alias
";

const SAMPLE_ISO3166: &str = "US\tUnited States\nGB\tBritain (UK)\nJP\tJapan\n";
const SAMPLE_ZONE1970: &str = "\
US\t+404251-0740023\tAmerica/New_York\tEastern (most areas)
GB\t+513030-0000731\tEurope/London\t
JP\t+353916+1394441\tAsia/Tokyo\t
";

fn setup_tzselect_dir(tag: &str) -> Scratch {
    let d = Scratch::dir(tag);
    std::fs::write(d.join("iso3166.tab"), SAMPLE_ISO3166).unwrap();
    std::fs::write(d.join("zone1970.tab"), SAMPLE_ZONE1970).unwrap();
    d
}

fn has_pt_interp(path: &Path) -> bool {
    let b = std::fs::read(path).unwrap();
    if b.len() < 64 || &b[0..4] != b"\x7fELF" {
        return false;
    }
    let phoff = usize::try_from(u64::from_le_bytes(b[32..40].try_into().unwrap())).unwrap();
    let phent = usize::from(u16::from_le_bytes(b[54..56].try_into().unwrap()));
    let phnum = usize::from(u16::from_le_bytes(b[56..58].try_into().unwrap()));
    (0..phnum).any(|i| {
        let off = phoff + i * phent;
        off + 4 <= b.len() && u32::from_le_bytes(b[off..off + 4].try_into().unwrap()) == 3
    })
}

// ------------------------------------------------------------------------------ §31.1

#[test]
fn s31_1_c_r1() {
    let row = manifest_row("system", "libc-bin", "usr/sbin/ldconfig").expect("ldconfig manifest row");
    assert_eq!((row[3], row[4], row[5]), ("file", "ldconfig", "0755"));
    assert!(!has_pt_interp(&niji_bin("ldconfig")), "ldconfig is a single static program without PT_INTERP");
}

#[test]
fn s31_1_c_r2() {
    let row = manifest_row("system", "libc-bin", "usr/bin/ldd").expect("ldd manifest row");
    assert_eq!((row[3], row[4], row[5]), ("file", "ldd", "0755"));
    assert!(niji_bin("ldd").is_file() && test_bin("ldd").is_file());
}

#[test]
fn s31_1_c_r3() {
    for (pkg, name) in [
        ("libc-bin", "getent"),
        ("libc-bin", "getconf"),
        ("libc-bin", "iconv"),
        ("libc-bin", "locale"),
        ("libc-bin", "localedef"),
        ("libc-bin", "zdump"),
        ("libc-dev-bin", "gencat"),
        ("libc-bin", "pldd"),
    ] {
        let row = manifest_row("system", pkg, &format!("usr/bin/{name}")).unwrap_or_else(|| panic!("missing manifest row for {pkg} usr/bin/{name}"));
        assert_eq!((row[3], row[4], row[5]), ("file", name, "0755"));
        assert!(niji_bin(name).is_file(), "target/niji/{name} missing");
    }
}

#[test]
fn s31_1_c_r4() {
    let row = manifest_row("system", "libc-bin", "usr/sbin/zic").expect("zic manifest row");
    assert_eq!((row[3], row[4], row[5]), ("file", "zic", "0755"));
    assert!(niji_bin("zic").is_file() && test_bin("zic").is_file());
}

#[test]
fn s31_1_c_r5() {
    let row = manifest_row("system", "libc-bin", "usr/bin/tzselect").expect("tzselect manifest row");
    assert_eq!((row[3], row[4], row[5]), ("file", "tzselect", "0755"));
    assert!(niji_bin("tzselect").is_file() && test_bin("tzselect").is_file());
}

#[test]
fn s31_1_c_r6() {
    let row = manifest_row("system", "libc-bin", "usr/bin/ld.so").expect("ld.so link row");
    assert_eq!((row[3], row[4]), ("link", "../lib64/ld-linux-x86-64.so.2"));
    let ld = niji_bin("ld-linux-x86-64.so.2");
    let o = run(&ld, &["--help"]);
    assert!(o.status.success(), "ld.so --help failed: {}", stderr(&o));
}

#[test]
fn s31_1_c_1() {
    let row = manifest_row("system", "libc-bin", "usr/sbin/ldconfig").expect("ldconfig row");
    assert_eq!(row[5], "0755");
    assert!(control_text().lines().any(|l| l == "libc-bin\tEssential\tyes"));
    let mode = std::fs::metadata(niji_bin("ldconfig")).unwrap().permissions().mode();
    assert_ne!(mode & 0o111, 0, "ldconfig must be executable");
}

#[test]
fn s31_1_c_2() {
    for name in ["ldconfig", "getent", "iconv", "locale", "localedef", "gencat", "pldd"] {
        let bin = util(name);
        for flag in ["-?", "--help", "--usage", "-V", "--version"] {
            let o = run(&bin, &[flag]);
            assert!(o.status.success(), "{name} {flag} failed: {}", stderr(&o));
        }
    }
    for name in ["ldd", "zic", "zdump", "tzselect", "getconf"] {
        let bin = util(name);
        for flag in ["--help", "--version"] {
            let o = run(&bin, &[flag]);
            assert!(o.status.success(), "{name} {flag} failed: {}", stderr(&o));
        }
    }
}

#[test]
fn s31_1_g_1() {
    for name in ["ldconfig", "ldd", "getent", "getconf", "iconv", "locale", "localedef", "zic", "zdump", "tzselect", "gencat", "pldd"] {
        let o = run(&util(name), &["--help"]);
        assert!(o.status.success(), "{name} --help failed: {}", stderr(&o));
        let out = stdout(&o);
        assert!(out.contains("Usage:") || out.contains("usage"), "{name} --help stdout: {out}");
    }
}

#[test]
fn s31_1_g_2() {
    for name in ["ldconfig", "ldd", "getent", "getconf", "iconv", "locale", "localedef", "zic", "zdump", "tzselect", "gencat", "pldd"] {
        let o = run(&util(name), &["--version"]);
        assert!(o.status.success(), "{name} --version failed: {}", stderr(&o));
        let first = stdout(&o).lines().next().unwrap_or_default().to_string();
        assert!(first.starts_with(&format!("{name} (libniji)")) && first.ends_with("2.39"), "{name} --version first line: {first:?}");
    }
}

#[test]
fn s31_1_f_1() {
    for name in ["ldconfig", "getent", "iconv", "locale", "localedef", "gencat", "pldd"] {
        let o = run(&util(name), &["--bogus-option"]);
        assert!(!o.status.success(), "{name} accepted --bogus-option");
        let err = stderr(&o);
        assert!(
            err.contains(&format!("Try `{name} --help' or `{name} --usage' for more information.")),
            "{name} --bogus-option stderr: {err}"
        );
    }
}

// ------------------------------------------------------------------------------ §31.2 ldconfig

#[test]
fn s31_2_c_1() {
    let dir = Scratch::dir("s31_2_c_1");
    std::fs::create_dir_all(dir.join("etc")).unwrap();
    std::fs::create_dir_all(dir.join("opt/lib")).unwrap();
    std::fs::write(dir.join("etc/ld.so.conf"), "/opt/lib\n").unwrap();
    std::fs::write(dir.join("opt/lib/libfoo.so.1.2"), sample_so_foo()).unwrap();
    let o = run(&util("ldconfig"), &["-r", &dir.s()]);
    assert!(o.status.success(), "ldconfig failed: {}", stderr(&o));
    assert!(dir.join("etc/ld.so.cache").is_file(), "cache not created");
    assert_eq!(std::fs::read_link(dir.join("opt/lib/libfoo.so.1")).unwrap(), Path::new("libfoo.so.1.2"));
}

#[test]
fn s31_2_c_2() {
    assert!(control_text().lines().any(|l| l == "libc-bin\ttriggers\tinterest-await ldconfig"));
    assert!(control_text().lines().any(|l| l == "libc6\ttriggers\tactivate-noawait ldconfig"));
    let row = manifest_row("system", "libc-bin", "DEBIAN/postinst").expect("libc-bin postinst");
    let postinst = std::fs::read_to_string(root().join("tools/deb").join(row[4])).unwrap();
    assert!(postinst.contains("ldconfig"), "libc-bin postinst must invoke ldconfig");
}

#[test]
fn s31_2_i_1() {
    let dir = Scratch::dir("s31_2_i_1");
    std::fs::create_dir_all(dir.join("etc")).unwrap();
    std::fs::create_dir_all(dir.join("libs")).unwrap();
    let lib = dir.join("libs/libfoo.so.1.0");
    std::fs::write(&lib, sample_so_foo()).unwrap();
    // -l links an individual library file directly.
    let o = run(&util("ldconfig"), &["-l", "-v", lib.to_str().unwrap()]);
    assert!(o.status.success(), "ldconfig -l failed: {}", stderr(&o));
    assert_eq!(std::fs::read_link(dir.join("libs/libfoo.so.1")).unwrap(), Path::new("libfoo.so.1.0"));
    // -n processes only operand directories and builds no cache.
    let dir2 = Scratch::dir("ldconfig_n");
    std::fs::write(dir2.join("libbar.so.2.0"), sample_so_bar()).unwrap();
    let o = run(&util("ldconfig"), &["-n", "-i", "-c", "new", &dir2.s()]);
    assert!(o.status.success(), "ldconfig -n failed: {}", stderr(&o));
    assert_eq!(std::fs::read_link(dir2.join("libbar.so.2")).unwrap(), Path::new("libbar.so.2.0"));
}

#[test]
fn s31_2_i_2() {
    let dir = Scratch::dir("s31_2_i_2");
    std::fs::create_dir_all(dir.join("etc/conf.d")).unwrap();
    std::fs::create_dir_all(dir.join("a")).unwrap();
    std::fs::create_dir_all(dir.join("b")).unwrap();
    std::fs::write(dir.join("etc/custom.conf"), "# comment\ninclude /etc/conf.d/*.conf\n").unwrap();
    std::fs::write(dir.join("etc/conf.d/01-a.conf"), "/a\n").unwrap();
    std::fs::write(dir.join("etc/conf.d/02-b.conf"), "/b\n").unwrap();
    std::fs::write(dir.join("a/libfoo.so.1.0"), sample_so_foo()).unwrap();
    std::fs::write(dir.join("b/libbar.so.2.0"), sample_so_bar()).unwrap();
    let o = run(&util("ldconfig"), &["-r", &dir.s(), "-f", "/etc/custom.conf", "-v"]);
    assert!(o.status.success(), "ldconfig -f failed: {}", stderr(&o));
    let out = stdout(&o);
    let pos_a = out.find("/a:").expect("/a scanned");
    let pos_b = out.find("/b:").expect("/b scanned");
    assert!(pos_a < pos_b, "include globs must be read in sorted order: {out}");
    let shipped_conf = std::fs::read_to_string(root().join("tools/deb/system/ld.so.conf")).unwrap();
    assert!(shipped_conf.contains("include /etc/ld.so.conf.d/*.conf"));
}

#[test]
fn s31_2_i_3() {
    let dir = Scratch::dir("s31_2_i_3");
    std::fs::create_dir_all(dir.join("etc")).unwrap();
    std::fs::create_dir_all(dir.join("custom")).unwrap();
    std::fs::create_dir_all(dir.join("usr/lib/x86_64-linux-gnu")).unwrap();
    std::fs::write(dir.join("etc/ld.so.conf"), "/custom\n/custom\n").unwrap();
    std::fs::write(dir.join("custom/libfoo.so.1.0"), sample_so_foo()).unwrap();
    std::fs::write(dir.join("usr/lib/x86_64-linux-gnu/libbar.so.2.0"), sample_so_bar()).unwrap();
    let o = run(&util("ldconfig"), &["-r", &dir.s(), "-v"]);
    assert!(o.status.success(), "ldconfig failed: {}", stderr(&o));
    let out = stdout(&o);
    let err = stderr(&o);
    assert!(err.contains("given more than once"), "duplicate directory diagnostic: {err}");
    let p_custom = out.find("/custom:").expect("/custom in -v");
    let p_trusted = out.find("/usr/lib/x86_64-linux-gnu:").expect("trusted dir in -v");
    assert!(p_custom < p_trusted, "trusted dirs must be scanned after configured ones: {out}");
    assert_eq!(out.matches("/custom: (from ").count(), 1, "duplicate dir scanned once: {out}");
}

#[test]
fn s31_2_i_4() {
    let dir = Scratch::dir("s31_2_i_4");
    std::fs::create_dir_all(dir.join("etc")).unwrap();
    std::fs::create_dir_all(dir.join("usr/lib")).unwrap();
    std::fs::write(dir.join("etc/ld.so.conf"), "").unwrap();
    std::fs::write(dir.join("usr/lib/libfoo.so.1.0"), sample_so_foo()).unwrap();
    let o = run(&util("ldconfig"), &["-r", &dir.s()]);
    assert!(o.status.success(), "unprivileged ldconfig -r failed: {}", stderr(&o));
    assert!(dir.join("etc/ld.so.cache").is_file());
    assert!(dir.join("usr/lib/libfoo.so.1").is_symlink());
}

#[test]
fn s31_2_g_1() {
    let dir = Scratch::dir("s31_2_g_1");
    std::fs::create_dir_all(dir.join("etc")).unwrap();
    std::fs::create_dir_all(dir.join("usr/lib")).unwrap();
    std::fs::write(dir.join("etc/ld.so.conf"), "").unwrap();
    std::fs::write(dir.join("usr/lib/libfoo.so.1.0"), sample_so_foo()).unwrap();
    let o = run(&util("ldconfig"), &["-r", &dir.s()]);
    assert!(o.status.success(), "ldconfig failed: {}", stderr(&o));
    let cache = std::fs::read(dir.join("etc/ld.so.cache")).unwrap();
    assert!(cache.starts_with(b"glibc-ld.so.cache1.1"), "cache magic: {:?}", &cache[..cache.len().min(24)]);
    let p = run(&util("ldconfig"), &["-p", "-C", dir.join("etc/ld.so.cache").to_str().unwrap()]);
    assert!(p.status.success(), "ldconfig -p failed: {}", stderr(&p));
    assert!(stdout(&p).contains("Cache generated by: ldconfig (libniji) 2.39"), "{}", stdout(&p));
}

#[test]
fn s31_2_g_2() {
    let dir = Scratch::dir("s31_2_g_2");
    std::fs::create_dir_all(dir.join("etc")).unwrap();
    std::fs::create_dir_all(dir.join("usr/lib")).unwrap();
    std::fs::write(dir.join("etc/ld.so.conf"), "").unwrap();
    std::fs::write(dir.join("etc/ld.so.cache"), b"stale").unwrap();
    std::fs::write(dir.join("usr/lib/libfoo.so.1.0"), sample_so_foo()).unwrap();
    let o = run(&util("ldconfig"), &["-r", &dir.s()]);
    assert!(o.status.success(), "ldconfig failed: {}", stderr(&o));
    assert!(!dir.join("etc/ld.so.cache~").exists(), "temporary cache file left behind");
    assert!(std::fs::read(dir.join("etc/ld.so.cache")).unwrap().starts_with(b"glibc-ld.so.cache1.1"));
}

#[test]
fn s31_2_g_3() {
    let d1 = Scratch::dir("ldconfig_det_a");
    let d2 = Scratch::dir("ldconfig_det_b");
    for (d, rev) in [(&d1, false), (&d2, true)] {
        std::fs::create_dir_all(d.join("etc")).unwrap();
        std::fs::create_dir_all(d.join("usr/lib")).unwrap();
        std::fs::write(d.join("etc/ld.so.conf"), "").unwrap();
        if rev {
            std::fs::write(d.join("usr/lib/libbar.so.2.0"), sample_so_bar()).unwrap();
            std::fs::write(d.join("usr/lib/libfoo.so.1.0"), sample_so_foo()).unwrap();
        } else {
            std::fs::write(d.join("usr/lib/libfoo.so.1.0"), sample_so_foo()).unwrap();
            std::fs::write(d.join("usr/lib/libbar.so.2.0"), sample_so_bar()).unwrap();
        }
        let o = run(&util("ldconfig"), &["-r", &d.s()]);
        assert!(o.status.success(), "ldconfig failed: {}", stderr(&o));
    }
    assert_eq!(
        std::fs::read(d1.join("etc/ld.so.cache")).unwrap(),
        std::fs::read(d2.join("etc/ld.so.cache")).unwrap(),
        "caches must be byte-identical"
    );
    // Truncated ELF is handled safely without crashing.
    std::fs::write(d1.join("usr/lib/libbad.so.1"), b"\x7fELF\x02\x01\x01\x00truncated").unwrap();
    let o = run(&util("ldconfig"), &["-r", &d1.s()]);
    assert!(o.status.success());
    assert!(stderr(&o).contains("is truncated"), "{}", stderr(&o));
}

#[test]
fn s31_2_g_4() {
    let dir = Scratch::dir("s31_2_g_4");
    std::fs::create_dir_all(dir.join("etc")).unwrap();
    std::fs::create_dir_all(dir.join("usr/lib")).unwrap();
    std::fs::write(dir.join("etc/ld.so.conf"), "").unwrap();
    for name in ["libfoo.so.1.2", "libfoo.so.1.9", "libfoo.so.1.10"] {
        std::fs::write(dir.join("usr/lib").join(name), sample_so_foo()).unwrap();
    }
    std::fs::write(dir.join("usr/lib/libplain.so.1"), sample_so_nosoname()).unwrap();
    symlink("libfoo.so.1.2", dir.join("usr/lib/libfoo.so")).unwrap();

    // -X makes no links, -N builds no cache.
    let o = run(&util("ldconfig"), &["-r", &dir.s(), "-X", "-N"]);
    assert!(o.status.success(), "{}", stderr(&o));
    assert!(!dir.join("usr/lib/libfoo.so.1").exists(), "-X must not create links");
    assert!(!dir.join("etc/ld.so.cache").exists(), "-N must not create cache");

    // Normal run: picks highest version 1.10, keeps dev link libfoo.so untouched.
    let o = run(&util("ldconfig"), &["-r", &dir.s()]);
    assert!(o.status.success(), "{}", stderr(&o));
    assert_eq!(std::fs::read_link(dir.join("usr/lib/libfoo.so.1")).unwrap(), Path::new("libfoo.so.1.10"));
    assert_eq!(std::fs::read_link(dir.join("usr/lib/libfoo.so")).unwrap(), Path::new("libfoo.so.1.2"));
    assert!(!dir.join("usr/lib/libplain.so.1").is_symlink());
}

#[test]
fn s31_2_g_5() {
    let dir = Scratch::dir("s31_2_g_5");
    std::fs::create_dir_all(dir.join("etc")).unwrap();
    std::fs::create_dir_all(dir.join("usr/lib")).unwrap();
    std::fs::write(dir.join("etc/ld.so.conf"), "/no-such-dir\n").unwrap();
    std::fs::write(dir.join("usr/lib/libfoo.so.1.0"), sample_so_foo()).unwrap();
    // Without -v: missing configured directory is silent.
    let quiet = run(&util("ldconfig"), &["-r", &dir.s(), "-X", "-N"]);
    assert!(quiet.status.success());
    assert!(!stderr(&quiet).contains("Can't stat"), "quiet stderr: {}", stderr(&quiet));
    // With -v: reports missing dir, directory header, and (changed) link.
    let verb = run(&util("ldconfig"), &["-r", &dir.s(), "-v"]);
    assert!(verb.status.success());
    assert!(stderr(&verb).contains("Can't stat /no-such-dir"), "verbose stderr: {}", stderr(&verb));
    let out = stdout(&verb);
    assert!(out.contains("/usr/lib: (from <builtin>:0)"), "{out}");
    assert!(out.contains("\tlibfoo.so.1 -> libfoo.so.1.0 (changed)"), "{out}");
}

#[test]
fn s31_2_g_6() {
    let dir = Scratch::dir("s31_2_g_6");
    std::fs::create_dir_all(dir.join("etc")).unwrap();
    std::fs::create_dir_all(dir.join("usr/lib")).unwrap();
    std::fs::write(dir.join("etc/ld.so.conf"), "").unwrap();
    std::fs::write(dir.join("usr/lib/libfoo.so.1.0"), sample_so_foo()).unwrap();
    assert!(run(&util("ldconfig"), &["-r", &dir.s()]).status.success());
    let cache = dir.join("etc/ld.so.cache");
    let o = run(&util("ldconfig"), &["-p", "-C", cache.to_str().unwrap()]);
    assert!(o.status.success(), "{}", stderr(&o));
    let out = stdout(&o);
    assert!(out.contains("libs found in cache `"), "{out}");
    assert!(out.contains("\tlibfoo.so.1 (libc6,x86-64) => /usr/lib/libfoo.so.1"), "{out}");
    assert!(out.contains("Cache generated by: ldconfig (libniji) 2.39"), "{out}");
}

#[test]
fn s31_2_f_1() {
    let dir = Scratch::dir("s31_2_f_1");
    let missing = dir.join("no-such-cache");
    let o = run(&util("ldconfig"), &["-p", "-C", missing.to_str().unwrap()]);
    assert_eq!(o.status.code(), Some(1));
    let err = stderr(&o);
    assert!(err.contains("Can't open cache file") && err.contains("No such file or directory"), "{err}");
}

#[test]
fn s31_2_f_2() {
    let dir = Scratch::dir("s31_2_f_2");
    std::fs::create_dir_all(dir.join("etc")).unwrap();
    std::fs::write(dir.join("etc/ld.so.conf"), "").unwrap();
    let bad_cache = dir.join("no-such-subdir/ld.so.cache");
    let o = run(&util("ldconfig"), &["-r", &dir.s(), "-C", "/no-such-subdir/ld.so.cache"]);
    assert_eq!(o.status.code(), Some(1));
    let err = stderr(&o);
    assert!(err.contains("Can't create temporary cache file") && err.contains("~"), "{err}");
    assert!(!bad_cache.exists());
}

#[test]
fn s31_2_f_3() {
    let dir = Scratch::dir("s31_2_f_3");
    std::fs::create_dir_all(dir.join("etc")).unwrap();
    std::fs::write(dir.join("etc/ld.so.conf"), "").unwrap();
    for fmt in ["old", "compat"] {
        let o = run(&util("ldconfig"), &["-r", &dir.s(), "-c", fmt]);
        assert_eq!(o.status.code(), Some(1), "ldconfig -c {fmt} must fail");
        assert!(!stderr(&o).is_empty(), "ldconfig -c {fmt} must report why");
        assert!(!dir.join("etc/ld.so.cache").exists(), "-c {fmt} must write nothing");
    }
    let ok = run(&util("ldconfig"), &["-r", &dir.s(), "-c", "new"]);
    assert!(ok.status.success(), "-c new failed: {}", stderr(&ok));
}

// ------------------------------------------------------------------------------ §31.3 ldd

#[test]
fn s31_3_c_1() {
    let target = test_bin("getent");
    let o_ldd = run(&util("ldd"), &[target.to_str().unwrap()]);
    let o_ld = run(&niji_bin("ld-linux-x86-64.so.2"), &["--list", target.to_str().unwrap()]);
    assert!(o_ldd.status.success() && o_ld.status.success());
    let names = |s: String| -> Vec<String> {
        s.lines()
            .filter_map(|l| l.strip_prefix('\t'))
            .map(|l| l.split_whitespace().next().unwrap_or_default().to_string())
            .collect()
    };
    assert_eq!(names(stdout(&o_ldd)), names(stdout(&o_ld)));
}

#[test]
fn s31_3_c_2() {
    let dir = Scratch::dir("s31_3_c_2");
    let sentinel = dir.join("ran");
    let src = dir.join("prog.c");
    let bin = dir.join("prog");
    std::fs::write(
        &src,
        format!("#include <stdio.h>\nint main(void) {{ FILE *f = fopen({:?}, \"w\"); if (f) fclose(f); return 0; }}\n", sentinel.to_str().unwrap()),
    )
    .unwrap();
    let cc = Command::new("cc")
        .args(["-O1", "-Wl,--dynamic-linker=/nonexistent/foreign-ld.so"])
        .arg(&src)
        .arg("-o")
        .arg(&bin)
        .output()
        .unwrap();
    assert!(cc.status.success(), "cc failed: {}", stderr(&cc));
    let o = run(&util("ldd"), &[bin.to_str().unwrap()]);
    assert!(!sentinel.exists(), "ldd must never execute the operand");
    assert!(
        stderr(&o).contains("is not libniji's loader: listed by libniji's loader's rules"),
        "foreign PT_INTERP stderr: {}",
        stderr(&o)
    );
}

#[test]
fn s31_3_i_1() {
    for flag in ["-d", "--data-relocs", "-r", "--function-relocs", "-u", "--unused"] {
        let o = run(&util("ldd"), &[flag, test_bin("getent").to_str().unwrap()]);
        assert!(!o.status.success(), "ldd {flag} must be refused");
        assert!(stderr(&o).contains("not supported"), "ldd {flag} stderr: {}", stderr(&o));
    }
    let o = run(&util("ldd"), &["--help"]);
    assert!(o.status.success() && stdout(&o).contains("--verbose"));
}

#[test]
fn s31_3_g_1() {
    let target = test_bin("getent");
    let o = run(&util("ldd"), &[target.to_str().unwrap()]);
    assert!(o.status.success(), "{}", stderr(&o));
    let out = stdout(&o);
    let lines: Vec<&str> = out.lines().collect();
    assert!(!lines.is_empty() && lines.iter().all(|l| l.starts_with('\t')), "{out}");
    assert!(lines.iter().any(|l| l.contains(" => ") && l.contains("(0x")), "{out}");
    // Missing dependency prints `=> not found`.
    let dir = Scratch::dir("s31_3_g_1");
    let missing_so = dir.join("libniji_missing_999.so");
    std::fs::write(&missing_so, build_so_bytes(Some("libniji_missing_999.so"))).unwrap();
    let src = dir.join("p.c");
    let bin = dir.join("p");
    std::fs::write(&src, "extern int niji_s31_sym(void); int main(void) { return niji_s31_sym(); }\n").unwrap();
    let cc = Command::new("cc").arg(&src).arg(&missing_so).arg("-o").arg(&bin).output().unwrap();
    assert!(cc.status.success(), "{}", stderr(&cc));
    std::fs::remove_file(&missing_so).unwrap();
    let o2 = run(&util("ldd"), &[bin.to_str().unwrap()]);
    assert!(stdout(&o2).contains("libniji_missing_999.so => not found"), "{}", stdout(&o2));
}

#[test]
fn s31_3_g_2() {
    let a = niji_bin("ldconfig");
    let b = niji_bin("getconf");
    let o = run(&util("ldd"), &[a.to_str().unwrap(), b.to_str().unwrap()]);
    assert!(o.status.success(), "{}", stderr(&o));
    let out = stdout(&o);
    assert!(out.contains(&format!("{}:\n", a.display())), "{out}");
    assert!(out.contains(&format!("{}:\n", b.display())), "{out}");
}

#[test]
fn s31_3_g_3() {
    let target = test_bin("getent");
    let o = run(&util("ldd"), &["-v", target.to_str().unwrap()]);
    assert!(o.status.success(), "{}", stderr(&o));
    let out = stdout(&o);
    assert!(out.contains("\n\tVersion information:\n"), "{out}");
    assert!(out.contains("(GLIBC_2.2.5) => "), "{out}");
}

#[test]
fn s31_3_g_4() {
    let o = run(&util("ldd"), &[niji_bin("ldconfig").to_str().unwrap()]);
    assert!(o.status.success(), "{}", stderr(&o));
    assert_eq!(stdout(&o), "\tstatically linked\n");
}

#[test]
fn s31_3_f_1() {
    let dir = Scratch::dir("s31_3_f_1");
    let txt = dir.join("notelf");
    std::fs::write(&txt, b"plain text\n").unwrap();
    let o = run(&util("ldd"), &[txt.to_str().unwrap()]);
    assert_eq!(o.status.code(), Some(1));
    assert_eq!(stderr(&o), "\tnot a dynamic executable\n");
}

#[test]
fn s31_3_f_2() {
    let dir = Scratch::dir("s31_3_f_2");
    let missing = dir.join("does-not-exist");
    let o = run(&util("ldd"), &[missing.to_str().unwrap()]);
    assert_eq!(o.status.code(), Some(1));
    assert!(stderr(&o).contains("No such file or directory"), "{}", stderr(&o));
}

#[test]
fn s31_3_f_3() {
    let o = run(&util("ldd"), &[]);
    assert_eq!(o.status.code(), Some(1));
    let err = stderr(&o);
    assert!(err.contains("ldd: missing file arguments") && err.contains("Try `ldd --help' for more information."), "{err}");
}

// ------------------------------------------------------------------------------ §31.4 getent

#[test]
fn s31_4_c_1() {
    let o = run(&util("getent"), &["passwd", "0"]);
    assert!(o.status.success(), "{}", stderr(&o));
    let line = stdout(&o);
    assert!(line.contains(":0:0:"), "passwd 0: {line}");
}

#[test]
fn s31_4_i_1() {
    let o = run(&util("getent"), &["--help"]);
    assert!(o.status.success());
    let out = stdout(&o);
    for db in [
        "ahosts", "ahostsv4", "ahostsv6", "aliases", "ethers", "group", "gshadow", "hosts",
        "initgroups", "netgroup", "networks", "passwd", "protocols", "rpc", "services", "shadow",
    ] {
        assert!(out.contains(db), "getent --help missing db {db}: {out}");
    }
    for opt in ["-A", "--no-addrconfig", "-i", "--no-idn", "-s", "--service=CONFIG"] {
        assert!(out.contains(opt), "getent --help missing opt {opt}: {out}");
    }
}

#[test]
fn s31_4_i_2() {
    let o = run(&util("getent"), &["-s", "files", "passwd", "root"]);
    assert!(o.status.success(), "{}", stderr(&o));
    assert!(stdout(&o).starts_with("root:"), "{}", stdout(&o));
    let o2 = run(&util("getent"), &["-s", "passwd:files", "passwd", "0"]);
    assert!(o2.status.success(), "{}", stderr(&o2));
    assert!(stdout(&o2).starts_with("root:"), "{}", stdout(&o2));
}

#[test]
fn s31_4_g_1() {
    let pw = run(&util("getent"), &["passwd", "root"]);
    assert!(pw.status.success(), "{}", stderr(&pw));
    let line = stdout(&pw);
    assert_eq!(line.trim_end().split(':').count(), 7, "passwd line format: {line}");
    let gr = run(&util("getent"), &["group", "0"]);
    assert!(gr.status.success(), "{}", stderr(&gr));
    assert_eq!(stdout(&gr).trim_end().split(':').count(), 4, "group line format: {}", stdout(&gr));
}

#[test]
fn s31_4_g_2() {
    let h = run(&util("getent"), &["hosts", "127.0.0.1"]);
    assert!(h.status.success(), "{}", stderr(&h));
    let hout = stdout(&h);
    assert!(hout.starts_with("127.0.0.1       "), "hosts 15-col padding: {hout:?}");

    let ah = run(&util("getent"), &["ahosts", "127.0.0.1"]);
    assert!(ah.status.success(), "{}", stderr(&ah));
    let ahout = stdout(&ah);
    assert!(ahout.contains("STREAM") && ahout.contains("DGRAM") && ahout.contains("RAW"), "{ahout}");

    let sv = run(&util("getent"), &["services", "22/tcp"]);
    if sv.status.success() {
        let svout = stdout(&sv);
        assert!(svout.len() > 22 && &svout[21..22] == " " && svout.contains("22/tcp"), "{svout:?}");
    }

    let ig = run(&util("getent"), &["initgroups", "root"]);
    assert!(ig.status.success(), "{}", stderr(&ig));
    assert!(stdout(&ig).starts_with("root                 "), "initgroups 21-col padding: {:?}", stdout(&ig));
}

#[test]
fn s31_4_g_3() {
    let o = run(&util("getent"), &["passwd"]);
    assert!(o.status.success(), "{}", stderr(&o));
    assert!(stdout(&o).lines().any(|l| l.starts_with("root:")), "{}", stdout(&o));
}

#[test]
fn s31_4_f_1() {
    let o = run(&util("getent"), &["passwd", "niji_no_such_user_99999"]);
    assert_eq!(o.status.code(), Some(2));
    assert!(o.stdout.is_empty(), "{}", stdout(&o));
}

#[test]
fn s31_4_f_2() {
    let o = run(&util("getent"), &["bogusdb"]);
    assert_eq!(o.status.code(), Some(1));
    assert!(stderr(&o).contains("Unknown database: bogusdb"), "{}", stderr(&o));
    assert!(stdout(&o).contains("Try `getent --help'"), "{}", stdout(&o));
}

#[test]
fn s31_4_f_3() {
    for db in ["initgroups", "ethers", "netgroup"] {
        let o = run(&util("getent"), &[db]);
        assert_eq!(o.status.code(), Some(3), "getent {db} exit code");
        assert!(stderr(&o).contains(&format!("Enumeration not supported on {db}")), "{}", stderr(&o));
    }
}

// ------------------------------------------------------------------------------ §31.5 getconf

#[test]
fn s31_5_c_1() {
    assert_eq!(stdout(&run(&util("getconf"), &["PAGESIZE"])), "4096\n");
    assert_eq!(stdout(&run(&util("getconf"), &["PATH"])), "/bin:/usr/bin\n");
    let n: i64 = stdout(&run(&util("getconf"), &["NAME_MAX", "/"])).trim().parse().unwrap();
    assert!(n >= 255, "NAME_MAX /: {n}");
}

#[test]
fn s31_5_i_1() {
    for args in [&["--help"][..], &["--version"], &["PAGESIZE"], &["NAME_MAX", "/"], &["-a", "/"]] {
        let o = run(&util("getconf"), args);
        assert!(o.status.success(), "getconf {args:?} failed: {}", stderr(&o));
    }
}

#[test]
fn s31_5_i_2() {
    let o = run(&util("getconf"), &["-a"]);
    assert!(o.status.success());
    let out = stdout(&o);
    for name in [
        "GNU_LIBC_VERSION",
        "GNU_LIBPTHREAD_VERSION",
        "PAGESIZE",
        "PAGE_SIZE",
        "_NPROCESSORS_ONLN",
        "LONG_BIT",
        "PATH",
        "LFS_CFLAGS",
        "POSIX_V7_LP64_OFF64_CFLAGS",
    ] {
        assert!(out.lines().any(|l| l.starts_with(name)), "getconf -a missing {name}");
    }
}

#[test]
fn s31_5_g_1() {
    let cases = [
        (&["PAGESIZE"][..], "4096\n"),
        (&["LONG_BIT"], "64\n"),
        (&["PATH"], "/bin:/usr/bin\n"),
        (&["GNU_LIBC_VERSION"], "glibc 2.39\n"),
        (&["GNU_LIBPTHREAD_VERSION"], "NPTL 2.39\n"),
        (&["LFS_CFLAGS"], "\n"),
        (&["POSIX_V7_LP64_OFF64_CFLAGS"], "-m64\n"),
    ];
    for (args, want) in cases {
        let o = run(&util("getconf"), args);
        assert!(o.status.success(), "getconf {args:?}: {}", stderr(&o));
        assert_eq!(stdout(&o), want, "getconf {args:?}");
    }
    let nproc: usize = stdout(&run(&util("getconf"), &["_NPROCESSORS_ONLN"])).trim().parse().unwrap();
    assert!(nproc >= 1, "_NPROCESSORS_ONLN={nproc}");
    let nm: usize = stdout(&run(&util("getconf"), &["NAME_MAX", "/"])).trim().parse().unwrap();
    assert!(nm >= 255, "NAME_MAX={nm}");
}

#[test]
fn s31_5_g_2() {
    let o = run(&util("getconf"), &["-a"]);
    assert!(o.status.success());
    let out = stdout(&o);
    for (name, val) in [("LONG_BIT", "64"), ("PAGESIZE", "4096"), ("GNU_LIBC_VERSION", "glibc 2.39")] {
        let line = out.lines().find(|l| l.starts_with(name) && l.as_bytes().get(name.len()) == Some(&b' ')).unwrap_or_else(|| panic!("missing {name}"));
        assert_eq!(&line[35..], val, "value column for {name}: {line:?}");
    }
}

#[test]
fn s31_5_g_3() {
    for spec in ["POSIX_V7_LP64_OFF64", "UNKNOWN_SPEC_NAME"] {
        let o = run(&util("getconf"), &["-v", spec, "LONG_BIT"]);
        assert!(o.status.success(), "getconf -v {spec}: {}", stderr(&o));
        assert_eq!(stdout(&o), "64\n");
    }
}

#[test]
fn s31_5_f_1() {
    let o = run(&util("getconf"), &["NO_SUCH_VAR_XYZ"]);
    assert_eq!(o.status.code(), Some(2));
    assert!(stderr(&o).contains("getconf: Unrecognized variable `NO_SUCH_VAR_XYZ'"), "{}", stderr(&o));
}

#[test]
fn s31_5_f_2() {
    let o = run(&util("getconf"), &["NAME_MAX"]);
    assert_eq!(o.status.code(), Some(2));
    assert!(stderr(&o).contains("Usage: getconf"), "{}", stderr(&o));
}

// ------------------------------------------------------------------------------ §31.6 iconv

#[test]
fn s31_6_c_1() {
    let o = run_stdin(&util("iconv"), &["-f", "UTF-8", "-t", "ISO-8859-1"], "caf\u{00e9}\n".as_bytes());
    assert!(o.status.success(), "{}", stderr(&o));
    assert_eq!(o.stdout, b"caf\xe9\n");
    let back = run_stdin(&util("iconv"), &["-f", "ISO-8859-1", "-t", "UTF-8"], &o.stdout);
    assert!(back.status.success(), "{}", stderr(&back));
    assert_eq!(back.stdout, "caf\u{00e9}\n".as_bytes());
}

#[test]
fn s31_6_i_1() {
    let o = run_stdin(&util("iconv"), &["--from-code=UTF-8", "--to-code=ASCII", "-s", "-"], b"hello\n");
    assert!(o.status.success(), "{}", stderr(&o));
    assert_eq!(o.stdout, b"hello\n");
    let help = stdout(&run(&util("iconv"), &["--help"]));
    for opt in ["-f", "-t", "-l", "-c", "-o", "-s", "--verbose"] {
        assert!(help.contains(opt), "iconv --help missing {opt}");
    }
}

#[test]
fn s31_6_i_2() {
    let o = run_stdin(&util("iconv"), &["-f", "UTF-8", "-t", "UTF-16LE"], b"AB");
    assert!(o.status.success(), "{}", stderr(&o));
    assert_eq!(o.stdout, b"A\x00B\x00");
    let list = stdout(&run(&util("iconv"), &["-l"]));
    assert!(list.contains("UTF-8//") && list.contains("ISO-8859-1//"), "{list}");
}

#[test]
fn s31_6_g_1() {
    let dir = Scratch::dir("s31_6_g_1");
    let inp = dir.join("in.txt");
    let outp = dir.join("out.txt");
    std::fs::write(&inp, "caf\u{00e9}").unwrap();
    let o = run(&util("iconv"), &["-f", "UTF-8", "-t", "ISO-8859-1", "-o", outp.to_str().unwrap(), inp.to_str().unwrap()]);
    assert!(o.status.success(), "{}", stderr(&o));
    assert!(o.stdout.is_empty());
    assert_eq!(std::fs::read(&outp).unwrap(), b"caf\xe9");
}

#[test]
fn s31_6_g_2() {
    let o = run_stdin(&util("iconv"), &["-f", "UTF-8", "-t", "ASCII", "-c"], "a\u{20ac}b\n".as_bytes());
    assert!(o.status.success(), "{}", stderr(&o));
    assert_eq!(o.stdout, b"ab\n");
    let tr = run_stdin(&util("iconv"), &["-f", "UTF-8", "-t", "ASCII//TRANSLIT"], "a\u{2603}b\n".as_bytes());
    assert!(tr.status.success(), "{}", stderr(&tr));
    assert_eq!(tr.stdout, b"a?b\n");
}

#[test]
fn s31_6_g_3() {
    let o = run(&util("iconv"), &["-l"]);
    assert!(o.status.success(), "{}", stderr(&o));
    let names: Vec<String> = stdout(&o)
        .lines()
        .map(|l| l.trim_end_matches('/').to_string())
        .filter(|l| !l.is_empty())
        .collect();
    assert!(!names.is_empty(), "iconv -l returned nothing");
    for sample in names.iter().step_by((names.len() / 12).max(1)) {
        let check = run_stdin(&util("iconv"), &["-f", sample, "-t", "UTF-8"], b"");
        assert!(check.status.success(), "iconv -l listed unconvertible name {sample:?}: {}", stderr(&check));
    }
}

#[test]
fn s31_6_f_1() {
    // Invalid byte sequence: writes prefix, reports byte offset, exits 1.
    let o = run_stdin(&util("iconv"), &["-f", "UTF-8", "-t", "UTF-8"], b"ab\xffcd");
    assert_eq!(o.status.code(), Some(1));
    assert_eq!(o.stdout, b"ab");
    assert!(stderr(&o).contains("illegal input sequence at position 2"), "{}", stderr(&o));
    // Unconvertible character without -c: exits 1.
    let o2 = run_stdin(&util("iconv"), &["-f", "UTF-8", "-t", "ASCII"], "a\u{20ac}b\n".as_bytes());
    assert_eq!(o2.status.code(), Some(1));
    assert_eq!(o2.stdout, b"a");
    assert!(stderr(&o2).contains("illegal input sequence at position 1"), "{}", stderr(&o2));
    // //IGNORE: writes remaining output, still reports message and exits 1.
    let o3 = run_stdin(&util("iconv"), &["-f", "UTF-8", "-t", "ISO-8859-1//IGNORE"], "a\u{20ac}b\n".as_bytes());
    assert_eq!(o3.status.code(), Some(1));
    assert_eq!(o3.stdout, b"ab\n");
    assert!(stderr(&o3).contains("illegal input sequence"), "{}", stderr(&o3));
}

#[test]
fn s31_6_f_2() {
    let o = run_stdin(&util("iconv"), &["-f", "NO_SUCH_CS", "-t", "UTF-8"], b"");
    assert_eq!(o.status.code(), Some(1));
    let err = stderr(&o);
    assert!(err.contains("conversion from `NO_SUCH_CS' is not supported") && err.contains("Try `iconv --help'"), "{err}");
    let o2 = run_stdin(&util("iconv"), &["-f", "UTF-8", "-t", "NO_SUCH_CS"], b"");
    assert_eq!(o2.status.code(), Some(1));
    assert!(stderr(&o2).contains("conversion to `NO_SUCH_CS' is not supported"), "{}", stderr(&o2));
}

#[test]
fn s31_6_f_3() {
    let dir = Scratch::dir("s31_6_f_3");
    let missing = dir.join("missing.txt");
    let o = run(&util("iconv"), &["-f", "UTF-8", "-t", "UTF-8", missing.to_str().unwrap()]);
    assert_eq!(o.status.code(), Some(1));
    let err = stderr(&o);
    assert!(err.contains("cannot open input file `") && err.contains("No such file or directory"), "{err}");
}

// ------------------------------------------------------------------------------ §31.7 locale

#[test]
fn s31_7_c_1() {
    let o = Command::new(util("locale")).env("LC_ALL", "C").arg("decimal_point").output().unwrap();
    assert!(o.status.success(), "{}", stderr(&o));
    assert_eq!(stdout(&o), ".\n");
}

#[test]
fn s31_7_i_1() {
    let help = stdout(&run(&util("locale"), &["--help"]));
    for opt in ["-a", "--all-locales", "-m", "--charmaps", "-c", "--category-name", "-k", "--keyword-name", "-v", "--verbose"] {
        assert!(help.contains(opt), "locale --help missing {opt}");
    }
}

#[test]
fn s31_7_i_2() {
    let o = Command::new(util("locale"))
        .env_clear()
        .env("LANG", "C")
        .env("LANGUAGE", "en")
        .env("LC_TIME", "POSIX")
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", stderr(&o));
    let out = stdout(&o);
    assert!(out.contains("LANG=C\n") && out.contains("LANGUAGE=en\n") && out.contains("LC_TIME=POSIX\n"), "{out}");
}

#[test]
fn s31_7_g_1() {
    let o = Command::new(util("locale"))
        .env_clear()
        .env("LANG", "C")
        .env("LC_NUMERIC", "POSIX")
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", stderr(&o));
    let out = stdout(&o);
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines.first(), Some(&"LANG=C"), "{out}");
    assert_eq!(lines.get(1), Some(&"LANGUAGE="), "{out}");
    assert!(lines.contains(&"LC_CTYPE=\"C\""), "derived from LANG is quoted: {out}");
    assert!(lines.contains(&"LC_NUMERIC=POSIX"), "explicit LC_NUMERIC is bare: {out}");
    assert_eq!(lines.last(), Some(&"LC_ALL="), "{out}");
}

#[test]
fn s31_7_g_2() {
    let o = run(&util("locale"), &["-a"]);
    assert!(o.status.success(), "{}", stderr(&o));
    let out = stdout(&o);
    for built in ["C", "C.utf8", "POSIX"] {
        assert!(out.lines().any(|l| l == built), "locale -a missing {built}: {out}");
    }
    let ov = run(&util("locale"), &["-a", "-v"]);
    assert!(ov.status.success(), "locale -a -v failed: {}", stderr(&ov));
}

#[test]
fn s31_7_g_3() {
    let o = run(&util("locale"), &["-m"]);
    if Path::new("/usr/share/i18n/charmaps").is_dir() {
        assert!(o.status.success(), "locale -m failed: {}", stderr(&o));
        assert!(!stdout(&o).trim().is_empty(), "locale -m listed nothing");
    } else {
        assert_eq!(o.status.code(), Some(1));
        assert!(stderr(&o).contains("cannot read character map directory"), "{}", stderr(&o));
    }
}

#[test]
fn s31_7_g_4() {
    let o = Command::new(util("locale")).env("LC_ALL", "POSIX").args(["-c", "-k", "LC_NUMERIC"]).output().unwrap();
    assert!(o.status.success(), "{}", stderr(&o));
    let out = stdout(&o);
    assert!(out.starts_with("LC_NUMERIC\n"), "{out}");
    assert!(out.contains("decimal_point=\".\"\n"), "{out}");
    assert!(out.contains("numeric-decimal-point-wc=46\n"), "{out}");
    let cm = Command::new(util("locale")).env("LC_ALL", "POSIX").arg("charmap").output().unwrap();
    assert!(cm.status.success());
    assert_eq!(stdout(&cm), "ANSI_X3.4-1968\n");
}

#[test]
fn s31_7_f_1() {
    let o = run(&util("locale"), &["no_such_keyword_xyz"]);
    assert_eq!(o.status.code(), Some(1));
    assert!(stderr(&o).contains("locale: unknown name \"no_such_keyword_xyz\""), "{}", stderr(&o));
}

#[test]
fn s31_7_f_2() {
    let o = Command::new(util("locale")).env_clear().env("LC_ALL", "no_such_locale_xyz").output().unwrap();
    assert_eq!(o.status.code(), Some(0));
    let err = stderr(&o);
    assert!(err.contains("Cannot set LC_CTYPE to default locale"), "{err}");
    assert!(err.contains("Cannot set LC_MESSAGES to default locale"), "{err}");
    assert!(err.contains("Cannot set LC_ALL to default locale"), "{err}");
    assert!(stdout(&o).contains("LC_ALL=no_such_locale_xyz\n"), "{}", stdout(&o));
}

// ------------------------------------------------------------------------------ §31.8 localedef

fn write_mini_inputs(dir: &Path) -> (PathBuf, PathBuf) {
    let cm = dir.join("MINI.cm");
    let src = dir.join("mini.src");
    std::fs::write(&cm, mini_charmap()).unwrap();
    std::fs::write(&src, MINI_LOCALE).unwrap();
    (cm, src)
}

#[test]
fn s31_8_c_1() {
    let dir = Scratch::dir("s31_8_c_1");
    let (cm, src) = write_mini_inputs(&dir);
    let out = dir.join("out.MINI");
    let o = run(&util("localedef"), &["--quiet", "-f", cm.to_str().unwrap(), "-i", src.to_str().unwrap(), out.to_str().unwrap()]);
    assert!(o.status.success(), "{}", stderr(&o));
    let num = std::fs::read(out.join("LC_NUMERIC")).unwrap();
    assert!(num.len() >= 4, "LC_NUMERIC written");
    // Archive form under --prefix.
    let pref = dir.join("pref");
    std::fs::create_dir_all(pref.join("usr/lib/locale")).unwrap();
    let oa = run(
        &util("localedef"),
        &["--quiet", "--prefix", pref.to_str().unwrap(), "-f", cm.to_str().unwrap(), "-i", src.to_str().unwrap(), "xx_YY.MINI"],
    );
    assert!(oa.status.success(), "{}", stderr(&oa));
    let arch = std::fs::read(pref.join("usr/lib/locale/locale-archive")).unwrap();
    assert!(arch.len() >= 4 && u32::from_le_bytes(arch[0..4].try_into().unwrap()) == 0xde02_0109, "archive magic");
}

#[test]
fn s31_8_i_1() {
    let help = stdout(&run(&util("localedef"), &["--help"]));
    for opt in [
        "--charmap", "--inputfile", "--repertoire-map", "--force", "--no-hard-links",
        "--no-warnings", "--posix", "--prefix", "--quiet", "--verbose", "--warnings",
        "--add-to-archive", "--alias-file", "--big-endian", "--delete-from-archive",
        "--list-archive", "--little-endian", "--no-archive", "--replace",
    ] {
        assert!(help.contains(opt), "localedef --help missing {opt}");
    }
}

#[test]
fn s31_8_i_2() {
    let help = stdout(&run(&util("localedef"), &["--help"]));
    assert!(help.contains("/usr/share/i18n/charmaps"), "{help}");
    assert!(help.contains("/usr/share/i18n/repertoiremaps"), "{help}");
    assert!(help.contains("/usr/lib/locale:/usr/share/i18n"), "{help}");
}

#[test]
fn s31_8_i_3() {
    let dir = Scratch::dir("s31_8_i_3");
    let cm = dir.join("MINI.cm");
    std::fs::write(&cm, mini_charmap()).unwrap();
    let out = dir.join("from_stdin");
    let o = run_stdin(&util("localedef"), &["--quiet", "-f", cm.to_str().unwrap(), out.to_str().unwrap()], MINI_LOCALE.as_bytes());
    assert!(o.status.success(), "{}", stderr(&o));
    assert!(out.join("LC_NUMERIC").is_file());
    // Diagnostic on stdin names `<stdin>`.
    let bad = run_stdin(&util("localedef"), &["--quiet", "-f", cm.to_str().unwrap(), dir.join("bad_stdin").to_str().unwrap()], b"bogus_outside\n");
    assert_eq!(bad.status.code(), Some(1));
    assert!(stderr(&bad).contains("<stdin>:1:"), "{}", stderr(&bad));
}

#[test]
fn s31_8_i_4() {
    let dir = Scratch::dir("s31_8_i_4");
    std::fs::create_dir_all(dir.join("i18n/locales")).unwrap();
    std::fs::create_dir_all(dir.join("i18n/charmaps")).unwrap();
    std::fs::write(dir.join("i18n/charmaps/MINICM"), mini_charmap()).unwrap();
    std::fs::write(dir.join("i18n/locales/minisrc"), MINI_LOCALE).unwrap();
    let out = dir.join("out_search");
    let o = Command::new(util("localedef"))
        .env("I18NPATH", dir.join("i18n"))
        .args(["--quiet", "-f", "MINICM", "-i", "minisrc", out.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(o.status.success(), "I18NPATH search failed: {}", stderr(&o));
    assert!(out.join("LC_NUMERIC").is_file());
}

#[test]
fn s31_8_i_5() {
    let dir = Scratch::dir("s31_8_i_5");
    let cm = dir.join("SYM.cm");
    let mut text = String::from("<code_set_name> SYM\n<mb_cur_max> 1\n<mb_cur_min> 1\nCHARMAP\n");
    for c in 0..128u32 {
        if c == 0x2c {
            text.push_str("<comma> /x2c\n");
        } else {
            text.push_str(&format!("<U{c:04X}> /x{c:02x}\n"));
        }
    }
    text.push_str("<my_eacute> /xe9 <U00E9>\nEND CHARMAP\n");
    std::fs::write(&cm, text).unwrap();
    let src = dir.join("sym.src");
    std::fs::write(
        &src,
        "LC_CTYPE\nupper <U0041>;<U0042>;<no-such>\nEND LC_CTYPE\n\
         LC_NUMERIC\ndecimal_point \"<comma>\"\nthousands_sep \"<my_eacute>\"\ngrouping -1\nEND LC_NUMERIC\n\
         LC_COLLATE\norder_start forward\n<U0041>\n<no-such> <no-such>\nUNDEFINED\norder_end\nEND LC_COLLATE\n",
    )
    .unwrap();
    let out = dir.join("out_sym");
    let o = run(&util("localedef"), &["--quiet", "-f", cm.to_str().unwrap(), "-i", src.to_str().unwrap(), out.to_str().unwrap()]);
    assert!(o.status.success(), "symbolic names failed: {}", stderr(&o));
    assert!(out.join("LC_CTYPE").is_file() && out.join("LC_NUMERIC").is_file() && out.join("LC_COLLATE").is_file());
}

#[test]
fn s31_8_g_1() {
    let dir = Scratch::dir("s31_8_g_1");
    let (cm, src) = write_mini_inputs(&dir);
    let out = dir.join("dirform");
    let o = run(&util("localedef"), &["--quiet", "-f", cm.to_str().unwrap(), "-i", src.to_str().unwrap(), out.to_str().unwrap()]);
    assert!(o.status.success(), "{}", stderr(&o));
    for f in [
        "LC_ADDRESS", "LC_COLLATE", "LC_CTYPE", "LC_IDENTIFICATION", "LC_MEASUREMENT",
        "LC_MESSAGES/SYS_LC_MESSAGES", "LC_MONETARY", "LC_NAME", "LC_NUMERIC", "LC_PAPER",
        "LC_TELEPHONE", "LC_TIME",
    ] {
        assert!(out.join(f).is_file(), "missing compiled category file {f}");
    }
}

#[test]
fn s31_8_g_2() {
    let dir = Scratch::dir("s31_8_g_2");
    let (cm, src) = write_mini_inputs(&dir);
    let pref = dir.join("pref");
    std::fs::create_dir_all(pref.join("usr/lib/locale")).unwrap();
    // Missing default archive lists nothing, exit 0.
    let empty = run(&util("localedef"), &["--prefix", pref.to_str().unwrap(), "--list-archive"]);
    assert!(empty.status.success() && empty.stdout.is_empty(), "{}", stderr(&empty));
    // Missing named archive exits 1.
    let bad = run(&util("localedef"), &["--list-archive", dir.join("nope").to_str().unwrap()]);
    assert_eq!(bad.status.code(), Some(1));
    assert!(stderr(&bad).contains("cannot open locale archive"), "{}", stderr(&bad));
    // Populated archive lists sorted names.
    for loc in ["zz_ZZ.MINI", "aa_AA.MINI"] {
        let o = run(&util("localedef"), &["--quiet", "--prefix", pref.to_str().unwrap(), "-f", cm.to_str().unwrap(), "-i", src.to_str().unwrap(), loc]);
        assert!(o.status.success(), "{}", stderr(&o));
    }
    let list = run(&util("localedef"), &["--list-archive", pref.join("usr/lib/locale/locale-archive").to_str().unwrap()]);
    assert!(list.status.success());
    assert_eq!(stdout(&list), "aa_AA.mini\nzz_ZZ.mini\n");
}

#[test]
fn s31_8_g_3() {
    let dir = Scratch::dir("s31_8_g_3");
    let (cm, src) = write_mini_inputs(&dir);
    let out = dir.join("undef_cats");
    let o = run(&util("localedef"), &["-f", cm.to_str().unwrap(), "-i", src.to_str().unwrap(), out.to_str().unwrap()]);
    assert_eq!(o.status.code(), Some(1));
    let err = stderr(&o);
    assert!(err.contains("[warning] No definition for LC_CTYPE category found"), "{err}");
    assert!(out.join("LC_CTYPE").is_file() && out.join("LC_TIME").is_file());
}

#[test]
fn s31_8_g_4() {
    let dir = Scratch::dir("s31_8_g_4");
    let (cm, src) = write_mini_inputs(&dir);
    let pref = dir.join("pref");
    std::fs::create_dir_all(pref.join("usr/lib/locale")).unwrap();
    // Bare name stored both bare and with normalized charmap codeset.
    let o = run(&util("localedef"), &["--quiet", "--prefix", pref.to_str().unwrap(), "-f", cm.to_str().unwrap(), "-i", src.to_str().unwrap(), "xx_YY"]);
    assert!(o.status.success(), "{}", stderr(&o));
    let list = stdout(&run(&util("localedef"), &["--prefix", pref.to_str().unwrap(), "--list-archive"]));
    assert_eq!(list, "xx_YY\nxx_YY.mini\n");
    // --no-archive writes <prefix>/usr/lib/locale/<normalized>.
    let o2 = run(&util("localedef"), &["--quiet", "--no-archive", "--prefix", pref.to_str().unwrap(), "-f", cm.to_str().unwrap(), "-i", src.to_str().unwrap(), "bb_BB.MINI"]);
    assert!(o2.status.success(), "{}", stderr(&o2));
    let loc_dir = pref.join("usr/lib/locale/bb_BB.mini");
    assert!(loc_dir.join("LC_NUMERIC").is_file());
    // --add-to-archive adds it, duplicate exits 255 without --replace, succeeds with --replace.
    let add = run(&util("localedef"), &["--prefix", pref.to_str().unwrap(), "--add-to-archive", loc_dir.to_str().unwrap()]);
    assert!(add.status.success() && stdout(&add).contains("Adding "), "{}{}", stdout(&add), stderr(&add));
    let dup = run(&util("localedef"), &["--prefix", pref.to_str().unwrap(), "--add-to-archive", loc_dir.to_str().unwrap()]);
    assert_eq!(dup.status.code(), Some(255));
    assert!(stderr(&dup).contains("already exists"), "{}", stderr(&dup));
    let rep = run(&util("localedef"), &["--prefix", pref.to_str().unwrap(), "--replace", "--add-to-archive", loc_dir.to_str().unwrap()]);
    assert!(rep.status.success(), "{}", stderr(&rep));
    // Missing dir to --add-to-archive is ignored, exit 0.
    let miss = run(&util("localedef"), &["--prefix", pref.to_str().unwrap(), "--add-to-archive", dir.join("missing").to_str().unwrap()]);
    assert!(miss.status.success() && stderr(&miss).contains("ignored"), "{}", stderr(&miss));
    // --delete-from-archive removes exact name; missing name prints message, exit 0.
    let del = run(&util("localedef"), &["--prefix", pref.to_str().unwrap(), "--delete-from-archive", "bb_BB.mini", "not_present"]);
    assert!(del.status.success() && stderr(&del).contains("not in archive"), "{}", stderr(&del));
    let after = stdout(&run(&util("localedef"), &["--prefix", pref.to_str().unwrap(), "--list-archive"]));
    assert!(!after.contains("bb_BB.mini"), "{after}");
}

#[test]
fn s31_8_g_5() {
    let dir = Scratch::dir("s31_8_g_5");
    let cm = dir.join("MINI.cm");
    std::fs::write(&cm, mini_charmap()).unwrap();
    // Transliteration maps <U20AC> -> "EUR" in ASCII charmap; <U2603> has no mapping -> unknown character warning.
    let src = dir.join("tr.src");
    std::fs::write(
        &src,
        "LC_CTYPE\ntranslit_start\n<U20AC> \"<U0045><U0055><U0052>\"\ntranslit_end\nEND LC_CTYPE\n\
         LC_NUMERIC\ndecimal_point \"<U20AC>\"\nthousands_sep \"\"\ngrouping -1\nEND LC_NUMERIC\n\
         LC_MESSAGES\nyesexpr \"<U005E><U0079>\"\nnoexpr \"<U005E><U006E>\"\nyesstr \"<U2603>\"\nnostr \"<U006E>\"\nEND LC_MESSAGES\n",
    )
    .unwrap();
    let out = dir.join("out_tr");
    let o = run(&util("localedef"), &["--quiet", "-f", cm.to_str().unwrap(), "-i", src.to_str().unwrap(), out.to_str().unwrap()]);
    assert_eq!(o.status.code(), Some(1), "{}", stderr(&o));
    let err = stderr(&o);
    assert!(err.contains("LC_MESSAGES: unknown character in field `yesstr'"), "{err}");
    assert!(!err.contains("decimal_point"), "transliterated decimal_point must not warn: {err}");
    assert!(out.join("LC_NUMERIC").is_file(), "output written without -c");
}

#[test]
fn s31_8_f_1() {
    let dir = Scratch::dir("s31_8_f_1");
    let (cm, src) = write_mini_inputs(&dir);
    let out1 = dir.join("no_src");
    let o1 = run(&util("localedef"), &["-f", cm.to_str().unwrap(), "-i", dir.join("missing.src").to_str().unwrap(), out1.to_str().unwrap()]);
    assert_eq!(o1.status.code(), Some(4));
    assert!(stderr(&o1).contains("[error]"), "{}", stderr(&o1));
    assert!(!out1.join("LC_NUMERIC").exists());

    let out2 = dir.join("no_cm");
    let o2 = run(&util("localedef"), &["-f", dir.join("missing.cm").to_str().unwrap(), "-i", src.to_str().unwrap(), out2.to_str().unwrap()]);
    assert_eq!(o2.status.code(), Some(4));
    assert!(stderr(&o2).contains("[error]"), "{}", stderr(&o2));
    assert!(!out2.join("LC_NUMERIC").exists());
}

#[test]
fn s31_8_f_2() {
    let dir = Scratch::dir("s31_8_f_2");
    let cm = dir.join("MINI.cm");
    std::fs::write(&cm, mini_charmap()).unwrap();
    // Outside any category: warning, output written, exit 1.
    let s1 = dir.join("outside.src");
    std::fs::write(&s1, format!("stray_token\n{MINI_LOCALE}")).unwrap();
    let o1_dir = dir.join("out_outside");
    let o1 = run(&util("localedef"), &["--quiet", "-f", cm.to_str().unwrap(), "-i", s1.to_str().unwrap(), o1_dir.to_str().unwrap()]);
    assert_eq!(o1.status.code(), Some(1));
    assert!(stderr(&o1).contains("not inside a locale definition section"), "{}", stderr(&o1));
    assert!(o1_dir.join("LC_NUMERIC").is_file());

    // Inside a category: exit 4 without -c, exit 1 with output under -c.
    let s2 = dir.join("inside.src");
    std::fs::write(&s2, "LC_NUMERIC\ndecimal_point \"<U002E>\" junk junk\nEND LC_NUMERIC\n").unwrap();
    let o2_dir = dir.join("out_inside_noc");
    let o2 = run(&util("localedef"), &["--quiet", "-f", cm.to_str().unwrap(), "-i", s2.to_str().unwrap(), o2_dir.to_str().unwrap()]);
    assert_eq!(o2.status.code(), Some(4));
    assert!(stderr(&o2).contains("LC_NUMERIC: syntax error"), "{}", stderr(&o2));
    assert!(!o2_dir.join("LC_NUMERIC").exists());

    let o3_dir = dir.join("out_inside_c");
    let o3 = run(&util("localedef"), &["--quiet", "-c", "-f", cm.to_str().unwrap(), "-i", s2.to_str().unwrap(), o3_dir.to_str().unwrap()]);
    assert_eq!(o3.status.code(), Some(1));
    assert!(o3_dir.join("LC_NUMERIC").is_file());
}

#[test]
fn s31_8_f_3() {
    let dir = Scratch::dir("s31_8_f_3");
    let cm = dir.join("MINI.cm");
    std::fs::write(&cm, mini_charmap()).unwrap();
    let bad = dir.join("empty_col.src");
    std::fs::write(&bad, "LC_COLLATE\nEND LC_COLLATE\n").unwrap();
    let out_bad = dir.join("out_bad");
    let o = run(&util("localedef"), &["-c", "--quiet", "-f", cm.to_str().unwrap(), "-i", bad.to_str().unwrap(), out_bad.to_str().unwrap()]);
    assert_eq!(o.status.code(), Some(1));
    let err = stderr(&o);
    assert!(err.contains("LC_COLLATE: empty category description not allowed") && err.contains("too many errors; giving up"), "{err}");
    assert!(!out_bad.join("LC_COLLATE").exists());

    let ok_src = dir.join("ok_col.src");
    std::fs::write(&ok_src, "LC_COLLATE\norder_start forward\norder_end\nEND LC_COLLATE\n").unwrap();
    let out_ok = dir.join("out_ok");
    let o2 = run(&util("localedef"), &["--quiet", "-f", cm.to_str().unwrap(), "-i", ok_src.to_str().unwrap(), out_ok.to_str().unwrap()]);
    assert!(o2.status.success(), "{}", stderr(&o2));
    assert!(out_ok.join("LC_COLLATE").is_file());
}

// ------------------------------------------------------------------------------ §31.9 zic

#[test]
fn s31_9_c_1() {
    let dir = Scratch::dir("s31_9_c_1");
    let src = dir.join("tz.src");
    let out = dir.join("zi");
    std::fs::write(&src, SAMPLE_ZIC).unwrap();
    let o = run(&util("zic"), &["-d", out.to_str().unwrap(), src.to_str().unwrap()]);
    assert!(o.status.success(), "zic failed: {}", stderr(&o));
    let zd = Command::new(util("zdump")).env("TZDIR", &out).args(["-V", "-c", "2022,2023", "Test/Zone"]).output().unwrap();
    assert!(zd.status.success(), "zdump failed: {}", stderr(&zd));
    assert!(stdout(&zd).contains("TZST") && stdout(&zd).contains("TZT"), "{}", stdout(&zd));
}

#[test]
fn s31_9_i_1() {
    let help = stdout(&run(&util("zic"), &["--help"]));
    for opt in ["--version", "--help", "-b", "-d", "-l", "-L", "-p", "-r", "-t"] {
        assert!(help.contains(opt), "zic --help missing {opt}");
    }
    let r = run(&util("zic"), &["-r", "@0"]);
    assert_eq!(r.status.code(), Some(1));
    assert!(stderr(&r).contains("-r is not supported"), "{}", stderr(&r));
}

#[test]
fn s31_9_i_2() {
    let dir = Scratch::dir("s31_9_i_2");
    let out = dir.join("zi");
    let sys_zi = Path::new("/usr/share/zoneinfo/tzdata.zi");
    if sys_zi.is_file() {
        let o = run(&util("zic"), &["-d", out.to_str().unwrap(), sys_zi.to_str().unwrap()]);
        assert!(o.status.success(), "zic on tzdata.zi failed: {}", stderr(&o));
        let lon = std::fs::read(out.join("Europe/London")).unwrap();
        assert!(lon.starts_with(b"TZif2") || lon.starts_with(b"TZif3"));
    } else {
        let src = dir.join("tz.src");
        std::fs::write(&src, SAMPLE_ZIC).unwrap();
        let o = run(&util("zic"), &["-d", out.to_str().unwrap(), src.to_str().unwrap()]);
        assert!(o.status.success(), "{}", stderr(&o));
        assert!(std::fs::read(out.join("Test/Zone")).unwrap().starts_with(b"TZif2"));
    }
}

#[test]
fn s31_9_g_1() {
    let dir = Scratch::dir("s31_9_g_1");
    let src = dir.join("tz.src");
    let out = dir.join("zi");
    std::fs::write(&src, SAMPLE_ZIC).unwrap();
    let o = run(&util("zic"), &["-d", out.to_str().unwrap(), src.to_str().unwrap()]);
    assert!(o.status.success(), "{}", stderr(&o));
    let z = std::fs::read(out.join("Test/Zone")).unwrap();
    let a = std::fs::read(out.join("Test/Alias")).unwrap();
    assert!(z.starts_with(b"TZif2") || z.starts_with(b"TZif3"));
    assert_eq!(z, a, "Link target and link file must match");
}

#[test]
fn s31_9_g_2() {
    let dir = Scratch::dir("s31_9_g_2");
    let src = dir.join("tz.src");
    std::fs::write(&src, SAMPLE_ZIC).unwrap();
    let d_def = dir.join("def");
    let d_fat = dir.join("fat");
    let d_slim = dir.join("slim");
    assert!(run(&util("zic"), &["-d", d_def.to_str().unwrap(), src.to_str().unwrap()]).status.success());
    assert!(run(&util("zic"), &["-b", "fat", "-d", d_fat.to_str().unwrap(), src.to_str().unwrap()]).status.success());
    assert!(run(&util("zic"), &["-b", "slim", "-d", d_slim.to_str().unwrap(), src.to_str().unwrap()]).status.success());
    let b_def = std::fs::read(d_def.join("Test/Zone")).unwrap();
    let b_fat = std::fs::read(d_fat.join("Test/Zone")).unwrap();
    let b_slim = std::fs::read(d_slim.join("Test/Zone")).unwrap();
    assert_eq!(b_def, b_fat, "-b fat must be the default");
    assert!(b_fat.len() > b_slim.len(), "fat ({}) must exceed slim ({})", b_fat.len(), b_slim.len());
}

#[test]
fn s31_9_g_3() {
    let dir = Scratch::dir("s31_9_g_3");
    let src = dir.join("tz.src");
    let out = dir.join("zi");
    std::fs::write(&src, SAMPLE_ZIC).unwrap();
    assert!(run(&util("zic"), &["-d", out.to_str().unwrap(), src.to_str().unwrap()]).status.success());
    let bytes = std::fs::read(out.join("Test/Zone")).unwrap();
    assert_eq!(bytes.last(), Some(&b'\n'));
    let footer_start = bytes[..bytes.len() - 1].iter().rposition(|&b| b == b'\n').unwrap() + 1;
    let footer = std::str::from_utf8(&bytes[footer_start..bytes.len() - 1]).unwrap();
    assert!(footer.contains("TZT0TZST") && footer.contains("M3.5.0") && footer.contains("M10.5.0"), "footer: {footer:?}");
}

#[test]
fn s31_9_f_1() {
    let dir = Scratch::dir("s31_9_f_1");
    let missing = dir.join("no-such-tz.src");
    let o = run(&util("zic"), &[missing.to_str().unwrap()]);
    assert_eq!(o.status.code(), Some(1));
    let err = stderr(&o);
    assert!(err.contains("Can't open") && err.contains("No such file or directory"), "{err}");
}

// ------------------------------------------------------------------------------ §31.10 zdump

fn compile_sample_tz(tag: &str) -> Scratch {
    let dir = Scratch::dir(tag);
    let src = dir.join("tz.src");
    std::fs::write(&src, SAMPLE_ZIC).unwrap();
    let o = run(&util("zic"), &["-d", dir.join("zi").to_str().unwrap(), src.to_str().unwrap()]);
    assert!(o.status.success(), "zic failed: {}", stderr(&o));
    dir
}

#[test]
fn s31_10_c_1() {
    let dir = compile_sample_tz("s31_10_c_1");
    let o = Command::new(util("zdump")).env("TZDIR", dir.join("zi")).arg("Test/Zone").output().unwrap();
    assert!(o.status.success(), "{}", stderr(&o));
    let out = stdout(&o);
    assert!(out.starts_with("Test/Zone  ") && (out.contains("TZT") || out.contains("TZST")), "{out}");
}

#[test]
fn s31_10_i_1() {
    let dir = compile_sample_tz("s31_10_i_1");
    let help = stdout(&run(&util("zdump"), &["--help"]));
    for opt in ["-c", "-t", "-i", "-v", "-V", "--help", "--version"] {
        assert!(help.contains(opt), "zdump --help missing {opt}");
    }
    let ot = Command::new(util("zdump"))
        .env("TZDIR", dir.join("zi"))
        .args(["-V", "-t", "1577836800,1609459200", "Test/Zone"])
        .output()
        .unwrap();
    assert!(ot.status.success() && stdout(&ot).contains("2020"), "{}{}", stdout(&ot), stderr(&ot));
}

#[test]
fn s31_10_g_1() {
    let dir = compile_sample_tz("s31_10_g_1");
    let o = Command::new(util("zdump")).env("TZDIR", dir.join("zi")).arg("Test/Zone").output().unwrap();
    assert!(o.status.success());
    let out = stdout(&o);
    let fields: Vec<&str> = out.split_whitespace().collect();
    // <zone> <Wday> <Mon> <DD> <HH:MM:SS> <YYYY> <ABBR>
    assert_eq!(fields.len(), 7, "plain zdump fields: {out:?}");
    assert_eq!(fields[0], "Test/Zone");
    assert!(fields[4].contains(':'), "time field: {out:?}");
}

#[test]
fn s31_10_g_2() {
    let dir = compile_sample_tz("s31_10_g_2");
    let ov = Command::new(util("zdump")).env("TZDIR", dir.join("zi")).args(["-v", "-c", "2021,2022", "Test/Zone"]).output().unwrap();
    assert!(ov.status.success());
    let vout = stdout(&ov);
    assert!(vout.contains("-9223372036854775808 = NULL"), "{vout}");
    assert!(vout.contains("9223372036854775807 = NULL"), "{vout}");
    assert!(vout.contains(" UT = ") && vout.contains("isdst=1 gmtoff=3600"), "{vout}");

    let ocap = Command::new(util("zdump")).env("TZDIR", dir.join("zi")).args(["-V", "-c", "2021,2022", "Test/Zone"]).output().unwrap();
    assert!(ocap.status.success());
    let capout = stdout(&ocap);
    assert!(!capout.contains("= NULL"), "-V must omit frame lines: {capout}");
    assert!(capout.contains("isdst=1 gmtoff=3600") && capout.contains("isdst=0 gmtoff=0"), "{capout}");
}

#[test]
fn s31_10_g_3() {
    let dir = compile_sample_tz("s31_10_g_3");
    let o = Command::new(util("zdump")).env("TZDIR", dir.join("zi")).args(["-i", "-c", "2021,2022", "Test/Zone"]).output().unwrap();
    assert!(o.status.success(), "{}", stderr(&o));
    let out = stdout(&o);
    assert!(out.starts_with("\nTZ=\"Test/Zone\"\n"), "{out:?}");
    assert!(out.contains("\t+01\tTZST\t1\n"), "{out:?}");
}

#[test]
fn s31_10_g_4() {
    let dir = Scratch::dir("s31_10_g_4");
    let src = dir.join("short.src");
    std::fs::write(&src, "Zone\tShort/Ab\t0:00\t-\tZZ\n").unwrap();
    assert!(run(&util("zic"), &["-d", dir.join("zi").to_str().unwrap(), src.to_str().unwrap()]).status.success());
    let o = Command::new(util("zdump")).env("TZDIR", dir.join("zi")).arg("Short/Ab").output().unwrap();
    assert!(o.status.success());
    assert!(
        stderr(&o).contains("warning: zone \"Short/Ab\" abbreviation \"ZZ\" has fewer than 3 characters"),
        "{}",
        stderr(&o)
    );
}

// ------------------------------------------------------------------------------ §31.11 tzselect

#[test]
fn s31_11_c_1() {
    let dir = setup_tzselect_dir("s31_11_c_1");
    // Continents sorted: 1) Americas, 2) Asia, 3) Europe -> select 2 (Asia -> Japan -> confirm 1 Yes).
    let mut child = Command::new(util("tzselect"))
        .env("TZDIR", &*dir)
        .env("LC_ALL", "C")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(b"2\n1\n").unwrap();
    let o = child.wait_with_output().unwrap();
    assert!(o.status.success(), "tzselect failed: {}", stderr(&o));
    assert_eq!(stdout(&o), "Asia/Tokyo\n");
}

#[test]
fn s31_11_i_1() {
    let dir = setup_tzselect_dir("s31_11_i_1");
    let help = stdout(&run(&util("tzselect"), &["--help"]));
    assert!(help.contains("-c") && help.contains("-n"), "{help}");
    let mut child = Command::new(util("tzselect"))
        .env("TZDIR", &*dir)
        .env("LC_ALL", "C")
        .args(["-c", "+4042-07403", "-n", "2"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(b"1\n1\n").unwrap();
    let o = child.wait_with_output().unwrap();
    assert!(o.status.success(), "{}", stderr(&o));
    assert_eq!(stdout(&o), "America/New_York\n");
}

#[test]
fn s31_11_i_2() {
    let empty = Scratch::dir("s31_11_i_2");
    let o = Command::new(util("tzselect")).env("TZDIR", &*empty).stdin(Stdio::null()).output().unwrap();
    assert_eq!(o.status.code(), Some(1));
    assert!(stderr(&o).contains("time zone files are not set up correctly"), "{}", stderr(&o));
}

#[test]
fn s31_11_g_1() {
    let dir = setup_tzselect_dir("s31_11_g_1");
    // Coordinates near Tokyo (+3539+13944): Asia/Tokyo must appear before Europe/London and America/New_York.
    let mut child = Command::new(util("tzselect"))
        .env("TZDIR", &*dir)
        .env("LC_ALL", "C")
        .args(["-c", "+3539+13944", "-n", "3"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(b"1\n1\n").unwrap();
    let o = child.wait_with_output().unwrap();
    assert!(o.status.success(), "{}", stderr(&o));
    let err = stderr(&o);
    let p_jp = err.find("Japan").expect("Japan in -c menu");
    let p_uk = err.find("Britain").expect("Britain in -c menu");
    assert!(p_jp < p_uk, "nearest zone must be listed first: {err}");
    assert_eq!(stdout(&o), "Asia/Tokyo\n");
}

#[test]
fn s31_11_f_1() {
    let dir = setup_tzselect_dir("s31_11_f_1");
    let o = Command::new(util("tzselect")).env("TZDIR", &*dir).stdin(Stdio::null()).output().unwrap();
    assert_eq!(o.status.code(), Some(1));
}

// ------------------------------------------------------------------------------ §31.12 gencat

#[test]
fn s31_12_c_1() {
    let dir = Scratch::dir("s31_12_c_1");
    let src = dir.join("m.msg");
    let cat = dir.join("m.cat");
    std::fs::write(&src, "$set 1\n1 hello\n2 world\n").unwrap();
    let o = run(&util("gencat"), &[cat.to_str().unwrap(), src.to_str().unwrap()]);
    assert!(o.status.success(), "{}", stderr(&o));
    let bytes = std::fs::read(&cat).unwrap();
    assert!(bytes.starts_with(&[0xde, 0x08, 0x04, 0x96]), "D.2.2 magic: {:x?}", &bytes[..4]);
    let cpath = std::ffi::CString::new(cat.to_str().unwrap()).unwrap();
    let h = niji_boundary::posix::s07_locale::catopen(cpath.as_ptr(), 0);
    assert_ne!(h as isize, -1, "catopen failed to open gencat output");
    let p = niji_boundary::posix::s07_locale::catgets(h, 1, 2, c"fallback".as_ptr());
    let n = niji_boundary::posix::s04_strings::strlen(p.cast_const());
    let mut got = vec![0u8; n];
    niji_boundary::posix::s04_strings::memcpy(got.as_mut_ptr().cast(), p.cast_const().cast(), n);
    assert_eq!(got, b"world");
    assert_eq!(niji_boundary::posix::s07_locale::catclose(h), 0);
}

#[test]
fn s31_12_i_1() {
    let dir = Scratch::dir("s31_12_i_1");
    let cat = dir.join("out.cat");
    let hdr = dir.join("out.h");
    let o = run_stdin(&util("gencat"), &["-H", hdr.to_str().unwrap(), "-o", cat.to_str().unwrap(), "-"], b"$set Main\nGreet hi\n");
    assert!(o.status.success(), "{}", stderr(&o));
    assert!(cat.is_file());
    let htext = std::fs::read_to_string(&hdr).unwrap();
    assert!(htext.contains("#define MainSet ") && htext.contains("#define MainGreet "), "{htext}");
    // Output to stdout (`-`).
    let o2 = run_stdin(&util("gencat"), &["-o", "-", "-"], b"$set 1\n1 ok\n");
    assert!(o2.status.success() && o2.stdout.starts_with(&[0xde, 0x08, 0x04, 0x96]));
}

#[test]
fn s31_12_g_1() {
    let dir = Scratch::dir("s31_12_g_1");
    let s1 = dir.join("s1.msg");
    let s2 = dir.join("s2.msg");
    let cat = dir.join("m.cat");
    std::fs::write(&s1, "$set 1\n1 hello\n2 world\n").unwrap();
    std::fs::write(&s2, "$set 1\n3 third\n").unwrap();
    assert!(run(&util("gencat"), &[cat.to_str().unwrap(), s1.to_str().unwrap()]).status.success());
    let b1 = std::fs::read(&cat).unwrap();
    assert_eq!(b1.len(), 72, "two-message catalog size");
    assert!(b1.starts_with(&[0xde, 0x08, 0x04, 0x96]));
    // Without --new, existing messages are merged.
    assert!(run(&util("gencat"), &[cat.to_str().unwrap(), s2.to_str().unwrap()]).status.success());
    let merged = std::fs::read(&cat).unwrap();
    assert!(merged.windows(5).any(|w| w == b"hello") && merged.windows(5).any(|w| w == b"third"));
    // With --new, existing messages are discarded.
    assert!(run(&util("gencat"), &["--new", cat.to_str().unwrap(), s2.to_str().unwrap()]).status.success());
    let fresh = std::fs::read(&cat).unwrap();
    assert!(!fresh.windows(5).any(|w| w == b"hello") && fresh.windows(5).any(|w| w == b"third"));
}

#[test]
fn s31_12_f_1() {
    let dir = Scratch::dir("s31_12_f_1");
    let missing = dir.join("no-such.msg");
    let out = dir.join("out.cat");
    let o = run(&util("gencat"), &[out.to_str().unwrap(), missing.to_str().unwrap()]);
    assert_eq!(o.status.code(), Some(1));
    let err = stderr(&o);
    assert!(err.contains("cannot open input file `") && err.contains("No such file or directory"), "{err}");
    assert!(!out.exists());
}

/// §31.12 Failure: Diagnostics for input read from `-`, `/dev/stdin`, or implicit stdin name
/// `*standard input*` and exit 1.
#[test]
fn s31_12_f_2() {
    let dir = Scratch::dir("s31_12_f_2");
    let products = root().join("target/niji");
    let loader = niji_bin("ld-linux-x86-64.so.2");
    let gencat = niji_bin("gencat");
    let lib_dir = products.to_str().unwrap();
    let gencat_s = gencat.to_str().unwrap();
    let input = b"$set 1\n$bogus\n1 ok\n";
    let want = "*standard input*:2: unknown directive `bogus': line ignored";
    for (tag, src) in [("dash", Some("-")), ("devstdin", Some("/dev/stdin")), ("implicit", None)] {
        let out = dir.join(format!("{tag}.cat"));
        let out_s = out.to_str().unwrap();
        let o = match src {
            Some(s) => run_stdin(&loader, &["--library-path", lib_dir, gencat_s, "-o", out_s, s], input),
            None => run_stdin(&loader, &["--library-path", lib_dir, gencat_s, "-o", out_s], input),
        };
        assert_eq!(o.status.code(), Some(1), "{tag}: expected exit 1, stderr={}", stderr(&o));
        let err = stderr(&o);
        assert!(err.contains(want), "{tag}: expected `{want}`, got: {err}");
    }
}

// ------------------------------------------------------------------------------ §31.13 pldd

/// Compile and run a traceable dynamic target that grants ptrace access (`PR_SET_PTRACER_ANY`)
/// and `dlopen`s `libm.so.6`, then inspect it with `pldd` and stop the target cleanly.
fn run_pldd_on_target(tag: &str) -> (String, Output) {
    use std::io::{BufRead, BufReader};
    let dir = Scratch::dir(tag);
    let src = dir.join("pldd_target.c");
    let exe = dir.join("pldd_target");
    std::fs::write(
        &src,
        r#"#include <dlfcn.h>
#include <stdio.h>
#include <sys/prctl.h>
#include <unistd.h>
int main(void) {
    prctl(PR_SET_PTRACER, PR_SET_PTRACER_ANY, 0, 0, 0);
    if (!dlopen("libm.so.6", RTLD_NOW)) return 1;
    printf("%d\n", (int)getpid());
    fflush(stdout);
    char b[64];
    while (read(0, b, sizeof b) > 0) {}
    return 0;
}
"#,
    )
    .unwrap();
    let cc = Command::new("cc").args(["-O1"]).arg(&src).arg("-o").arg(&exe).output().unwrap();
    assert!(cc.status.success(), "cc pldd_target failed: {}", stderr(&cc));
    let mut child = Command::new(&exe)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut pid = String::new();
    BufReader::new(child.stdout.take().unwrap()).read_line(&mut pid).unwrap();
    let pid = pid.trim().to_string();
    assert!(!pid.is_empty(), "pldd_target did not print its pid");
    let o = run(&util("pldd"), &[&pid]);
    drop(child.stdin.take());
    let _ = child.wait();
    (pid, o)
}

#[test]
fn s31_13_c_1() {
    let (_, o) = run_pldd_on_target("s31_13_c_1");
    assert!(o.status.success(), "pldd failed: {}", stderr(&o));
    let out = stdout(&o);
    assert!(out.contains("libc") && out.contains("libm.so.6"), "pldd must list libc and dlopen'd libm.so.6: {out}");
}

#[test]
fn s31_13_i_1() {
    for flag in ["-?", "--help", "--usage", "-V", "--version"] {
        let o = run(&util("pldd"), &[flag]);
        assert!(o.status.success(), "pldd {flag}: {}", stderr(&o));
    }
}

#[test]
fn s31_13_g_1() {
    let (pid, o) = run_pldd_on_target("s31_13_g_1");
    assert!(o.status.success(), "pldd failed: {}", stderr(&o));
    let out = stdout(&o);
    let mut lines = out.lines();
    let first = lines.next().expect("pldd header line");
    let (pid_part, exe_part) = first.split_once(":\t").expect("pldd header `<pid>:\\t<exe>`");
    assert!(pid_part == pid && exe_part.contains("pldd_target"), "header: {first:?}");
    let objs: Vec<&str> = lines.collect();
    assert!(!objs.is_empty() && objs.iter().any(|l| l.contains("libc")) && objs.iter().any(|l| l.contains("libm.so.6")), "objects: {objs:?}");
}

#[test]
fn s31_13_f_1() {
    let o = run(&util("pldd"), &[]);
    assert_eq!(o.status.code(), Some(1));
    let err = stderr(&o);
    assert!(err.contains("Exactly one parameter with process ID required.") && err.contains("Try `pldd --help'"), "{err}");
}

#[test]
fn s31_13_f_2() {
    let o = run(&util("pldd"), &["999999999"]);
    assert_eq!(o.status.code(), Some(1));
    let err = stderr(&o);
    assert!(err.contains("cannot open /proc/999999999: No such file or directory"), "{err}");
}

#[test]
fn s31_13_f_3() {
    let pldd = util("pldd");
    let o = Command::new("sh")
        .args(["-c", r#"exec "$1" $$"#, "_", pldd.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(1));
    let err = stderr(&o);
    assert!(err.contains("cannot attach to process") && err.contains("Operation not permitted"), "{err}");
}

// ------------------------------------------------------------------------------ §31.14

#[test]
fn s31_14_c_1() {
    let m = manifest_text();
    for omitted in ["iconvconfig", "etc/bindresvport.blacklist", "usr/bin/sprof", "usr/bin/sotruss", "usr/bin/mtrace", "nscd"] {
        assert!(
            !m.lines().filter(|l| !l.starts_with('#')).any(|l| l.split('\t').nth(2).is_some_and(|p| p.ends_with(omitted))),
            "omitted file {omitted} must not be shipped in manifest.tsv"
        );
    }
}

#[test]
fn s31_14_c_2() {
    for cmd in ["locale-gen", "update-locale", "validlocale"] {
        let row = manifest_row("system", "locales", &format!("usr/sbin/{cmd}")).unwrap_or_else(|| panic!("missing locales row for {cmd}"));
        assert_eq!((row[3], row[4]), ("link", "../bin/localedef"));
    }
    let dir = Scratch::dir("s31_14_c_2");
    let ul = dir.join("update-locale");
    symlink(niji_bin("localedef"), &ul).unwrap();
    let help = run(&ul, &["--help"]);
    assert!(help.status.success(), "{}", stderr(&help));
    assert!(stderr(&help).contains("Usage: update-locale"), "{}", stderr(&help));
    let conf = dir.join("locale.conf");
    let o = run(&ul, &["--no-checks", &format!("--locale-file={}", conf.display()), "LANG=C.UTF-8"]);
    assert!(o.status.success(), "{}", stderr(&o));
    let text = std::fs::read_to_string(&conf).unwrap();
    assert!(text.contains("LANG=C.UTF-8\n"), "{text}");
}
