//! PROBE-VERSION-STAMP: `tools/probe/remote.sh --install` records the git blob id of the copied `tools/probe/probe`
//! in `~/bin/probe.stamp`; every other mode refuses (exit 2, "probe on keke is stale: run tools/probe/remote.sh
//! --install" on stderr) when that stamp is not the caller's blob, so a stale `~/bin/probe` is never used silently.
//! The lab host is simulated: `ssh` and `scp` on PATH are scratch scripts that run the remote command, or copy the
//! file, against a scratch HOME on this machine. `~/bin/probe` is then replaced by a stub that prints a marker, so
//! the test sees whether the remote probe ran; the stamp, not the file content, is what the check reads.
//!
//! Trace: no spec clause (probe tooling).

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

const STALE: &str = "probe on keke is stale: run tools/probe/remote.sh --install";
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
        .env("NIJI_HOST_KEKE", "fake-keke")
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
        assert!(stderr.contains(STALE), "{what} {args:?}: {stderr:?}");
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
