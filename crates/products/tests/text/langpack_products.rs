//! gettext's language-pack directory end to end (spec §7.7; D-7.5; owner ruling 2026-10-22,
//! #411): `tests/oracle/langpack_diff.c` built against the host C library and statically against
//! libniji's products, each run by `tests/oracle/langpack_run.sh` (fixture `/usr/share/locale` and
//! `/usr/share/locale-langpack` in an unprivileged user and mount namespace); the outputs must be
//! identical. Needs the products (`cargo xtask so`), a C compiler, `msgfmt`, `unshare -r -m` and
//! the `en_US.UTF-8` locale; without them the test says so and passes.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]
#[path = "../../../core/tests/support/skip_note.rs"]
mod skip_note;

#[path = "../../../core/tests/support/timeout.rs"]
mod timeout;
#[path = "../../../core/tests/support/oracle.rs"]
mod oracle;
use oracle::root;
use std::path::Path;

fn build(out: &Path, niji: bool) -> bool {
    oracle::build_pair("crates/core/tests/oracle/langpack_diff.c").build(out, niji)
}

#[test]
fn langpack_equals_the_reference() {
    // Clauses: s7_7_c_3 (D-7.5).
    let r = root();
    assert!(r.join("target/niji/libc.a").exists(), "the products are missing: run `cargo xtask so`");
    if skip_note::missing("cc") {
        skip_note::skipped("skipped: no C compiler");
        return;
    }
    let dir = r.join("target/test-oracles");
    std::fs::create_dir_all(&dir).unwrap();
    let (host, ours) = (dir.join("langpack_diff_host"), dir.join("langpack_diff_niji"));
    assert!(build(&host, false) && build(&ours, true), "the oracle does not build");
    let script = r.join("crates/core/tests/oracle/langpack_run.sh");
    let run = |exe: &Path, scratch: &str| -> Option<String> {
        // langpack_run.sh runs `unshare -r`: contained (support/contain.rs).
        let o = oracle::contain::user("timeout").arg(timeout::secs(60)).arg("sh").arg(&script).arg(exe).arg(dir.join(scratch)).env_clear().env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin").output().unwrap();
        if o.status.code() == Some(77) {
            return None;
        }
        assert!(o.status.success(), "{} failed: {:?}\n{}", exe.display(), o.status, String::from_utf8_lossy(&o.stderr));
        Some(String::from_utf8_lossy(&o.stdout).into_owned())
    };
    let Some(want) = run(&host, "langpack-host") else {
        skip_note::skipped("skipped: needs msgfmt, unshare -r -m and the en_US.UTF-8 locale");
        return;
    };
    let got = run(&ours, "langpack-niji").unwrap();
    assert!(want.contains("dgettext lponly: langpack"), "the reference does not search the language-pack directory here:\n{want}");
    assert_eq!(got, want, "libniji (left) against the reference (right)");
}
