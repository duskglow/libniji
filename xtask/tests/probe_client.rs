//! PROBE-NIJI-TREE: the probe client (`tools/probe/probe`) has no default libniji tree. Running a probe or its
//! self-test without `--niji` must exit 2 with a message naming the option, before it reads the source, builds or
//! runs anything; with `--niji` the option is taken (an absent tree then fails on the tree, not on the option). HOME
//! is a fresh scratch directory, so the client can reach no tree, cache or `~/bin/shared` of the host running the test.
//!
//! Also PROBE-VERSION-STAMP (below): remote.sh refuses a stale or unstamped ~/bin/probe on the lab host.
//!
//! Trace: no spec clause (probe tooling).

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

fn scratch(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("probe-client-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).expect("make a scratch HOME");
    d
}

fn probe(home: &PathBuf, args: &[&str]) -> (Option<i32>, String, String) {
    let client = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tools/probe/probe");
    let out = Command::new("python3")
        .arg(&client)
        .args(args)
        .current_dir(home)
        .env("HOME", home)
        .env("PROBE_CACHE", home.join("cache"))
        .env("PROBE_SLOT", "1")
        .output()
        .expect("run python3 on the probe client");
    (out.status.code(), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
}

#[test]
fn a_probe_without_niji_exits_2_naming_the_option() {
    // Trace: no spec clause (probe tooling; PROBE-NIJI-TREE).
    let home = scratch("required");
    // The source does not exist: a client that fell back to a default tree would fail on it, or on the tree.
    for args in [&["no-such-probe.c"][..], &["no-such-probe.c", "--json"][..], &["--selftest"][..]] {
        let (code, stdout, stderr) = probe(&home, args);
        assert_eq!(code, Some(2), "probe {args:?}: stdout {stdout:?} stderr {stderr:?}");
        assert!(stderr.contains("--niji <tree> is required") && stderr.contains("~/w/<role>"), "probe {args:?}: {stderr:?}");
        assert!(stdout.is_empty(), "probe {args:?}: {stdout:?}");
    }
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn a_probe_with_niji_takes_that_tree() {
    // Trace: no spec clause (probe tooling; PROBE-NIJI-TREE).
    let home = scratch("given");
    let src = home.join("p.c");
    std::fs::write(&src, "// probe client test\nint main(void){ return 0; }\n").expect("write the probe source");
    let tree = home.join("no-such-tree");
    let (code, stdout, stderr) = probe(&home, &[src.to_str().unwrap(), "--niji", tree.to_str().unwrap()]);
    assert_eq!(code, Some(2), "stdout {stdout:?} stderr {stderr:?}");
    assert!(stderr.contains(&format!("no libniji tree at {}", tree.display())), "{stderr:?}");
    assert!(!stderr.contains("is required"), "{stderr:?}");
    let _ = std::fs::remove_dir_all(&home);
}

// PROBE-VERSION-STAMP: tools/probe/remote.sh --install stamps ~/bin/probe.stamp with the blob id of the copied
// tools/probe/probe; every other mode refuses (exit 2, "probe on <host> is stale ...") when the stamp is not the
// caller's blob. The lab host is simulated: fake ssh and scp on PATH act on a scratch HOME, and ~/bin/probe is then
// a stub that prints a marker, so the test sees whether the remote probe ran.

// The host name in the message comes from remote.sh's host map; the test checks the rest of it.
const STALE: &str = " is stale: run tools/probe/remote.sh --install";
const RAN: &str = "STUB-PROBE-RAN";

fn script(path: &Path, body: &str) {
    std::fs::write(path, body).expect("write a fake tool");
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).expect("chmod a fake tool");
}

/// A scratch "lab host": HOME with ~/bin, and a bin directory holding fake ssh and scp.
fn lab(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("probe-stamp-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("home/bin")).expect("make the scratch HOME");
    std::fs::create_dir_all(d.join("fakebin")).expect("make the fake tool directory");
    // ssh -o K=V ... DEST CMD...: run CMD (joined with spaces, as ssh does) under bash with the scratch HOME.
    script(
        &d.join("fakebin/ssh"),
        "#!/bin/bash\nwhile [ \"$1\" = -o ]; do shift 2; done\nshift\nexec bash -c \"$*\"\n",
    );
    // scp -o K=V SRC DEST:PATH: copy SRC to $HOME/PATH.
    script(
        &d.join("fakebin/scp"),
        "#!/bin/bash\nwhile [ \"$1\" = -o ]; do shift 2; done\nexec cp \"$1\" \"$HOME/${2#*:}\"\n",
    );
    d
}

fn remote(lab: &Path, args: &[&str]) -> (Option<i32>, String, String) {
    let sh = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tools/probe/remote.sh");
    let path = format!("{}:{}", lab.join("fakebin").display(), std::env::var("PATH").unwrap_or_default());
    let out = Command::new("bash")
        .arg(&sh)
        .args(args)
        .current_dir(lab)
        .env("HOME", lab.join("home"))
        .env("PATH", path)
        // The fake ssh ignores the destination; keep the operator's host map out so lab_addr falls back to the bare name.
        .env_remove("NIJI_LAB_HOSTS")
        .env_remove("NIJI_OPS")
        .output()
        .expect("run tools/probe/remote.sh");
    (out.status.code(), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
}

fn caller_blob() -> String {
    let probe = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tools/probe/probe");
    let out = Command::new("git").args(["hash-object", "--no-filters"]).arg(&probe).output().expect("run git hash-object");
    assert!(out.status.success(), "git hash-object: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).expect("blob id is text").trim().to_string()
}

/// Install, then swap the installed probe for a stub that prints RAN and its arguments.
fn install(lab: &Path) {
    let (code, stdout, stderr) = remote(lab, &["--install"]);
    assert_eq!(code, Some(0), "install: stdout {stdout:?} stderr {stderr:?}");
    let home = lab.join("home");
    let stamp = std::fs::read_to_string(home.join("bin/probe.stamp")).expect("install writes ~/bin/probe.stamp");
    assert_eq!(stamp.trim(), caller_blob(), "the stamp is the blob of the installed file");
    let installed = std::fs::read(home.join("bin/probe")).expect("install copies ~/bin/probe");
    let source = std::fs::read(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tools/probe/probe")).unwrap();
    assert!(installed == source, "the installed copy is the caller's tools/probe/probe");
    script(&home.join("bin/probe"), &format!("#!/bin/bash\necho {RAN} \"$@\"\n"));
}

fn assert_refused(lab: &Path, what: &str) {
    let src = lab.join("p.c");
    std::fs::write(&src, "// stamp test\nint main(void){ return 0; }\n").unwrap();
    for args in [&["--find", "word"][..], &[src.to_str().unwrap(), "--niji", "~/w/r1"][..]] {
        let (code, stdout, stderr) = remote(lab, args);
        assert_eq!(code, Some(2), "{what} {args:?}: stdout {stdout:?} stderr {stderr:?}");
        assert!(stderr.starts_with("probe on ") && stderr.contains(STALE), "{what} {args:?}: {stderr:?}");
        assert!(!stdout.contains(RAN), "{what} {args:?}: the probe ran: {stdout:?}");
        // Refused before anything is uploaded.
        let uploaded = std::fs::read_dir(lab.join("home/probe-in")).map(|d| d.count()).unwrap_or(0);
        assert_eq!(uploaded, 0, "{what} {args:?}: a file was uploaded");
    }
}

#[test]
fn a_fresh_install_passes() {
    // Trace: no spec clause (probe tooling; PROBE-VERSION-STAMP).
    let lab = lab("fresh");
    install(&lab);
    let (code, stdout, stderr) = remote(&lab, &["--find", "word"]);
    assert_eq!(code, Some(0), "stdout {stdout:?} stderr {stderr:?}");
    assert!(stdout.contains(&format!("{RAN} --find word")), "{stdout:?}");
    assert!(!stderr.contains("stale"), "{stderr:?}");
    let _ = std::fs::remove_dir_all(&lab);
}

#[test]
fn a_stale_stamp_is_refused() {
    // Trace: no spec clause (probe tooling; PROBE-VERSION-STAMP).
    let lab = lab("stale");
    install(&lab);
    std::fs::remove_dir_all(lab.join("home/probe-in")).unwrap();
    // The blob of some other probe version.
    std::fs::write(lab.join("home/bin/probe.stamp"), "0123456789abcdef0123456789abcdef01234567\n").unwrap();
    assert_refused(&lab, "stale stamp");
    let _ = std::fs::remove_dir_all(&lab);
}

#[test]
fn a_host_with_no_stamp_is_refused() {
    // Trace: no spec clause (probe tooling; PROBE-VERSION-STAMP).
    // A probe copied before stamps existed (or never installed): no ~/bin/probe.stamp.
    let lab = lab("nostamp");
    script(&lab.join("home/bin/probe"), &format!("#!/bin/bash\necho {RAN} \"$@\"\n"));
    assert_refused(&lab, "no stamp");
    let _ = std::fs::remove_dir_all(&lab);
}
