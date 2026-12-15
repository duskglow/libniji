//! The freshness check of `support/oracle.rs` (shared test programs under `target/test-oracles`)
//! depends on the contents of the inputs, not on file-system timestamps (owner rule 2026-10-21:
//! nothing depends on timestamp granularity). A header edited to the same length, with its
//! modification time put back to the old value (what a file system with coarse timestamps does to
//! an edit made right after a build), must still force a rebuild; an unchanged input must not.
//!
//! Needs a C compiler (`cc`); without one the test says so and passes.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing, clippy::arithmetic_side_effects, missing_docs)]
#[path = "support/skip_note.rs"]
mod skip_note;

#[path = "support/oracle.rs"]
mod oracle;

#[path = "support/scratch.rs"]
mod scratch;
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::process::Command;

/// Compile `dir/main.c`; with `include_dir` the directory is also named by `-I`, without it the
/// header is found only because it sits beside the source (a quoted include).
fn compile(dir: &Path, out: &Path, include_dir: bool) -> bool {
    let mut cc = Command::new("cc");
    cc.arg(dir.join("main.c"));
    if include_dir {
        cc.arg("-I").arg(dir);
    }
    oracle::build_quiet(cc, out)
}

fn exit_code(out: &Path) -> i32 {
    Command::new(out).status().unwrap().code().unwrap()
}

#[test]
fn oracle_freshness_follows_content_not_mtime() {
    // Trace: no spec clause (test-harness behaviour; owner rule 2026-10-21, no file-system dependence).
    freshness_follows_content(true, "oracle-fresh-i");
}

/// The header is named by no `-I` and no argument: only its place beside `main.c` ties it to the
/// build, so a freshness check that looks only at the named files and `-I` directories misses it.
#[test]
fn oracle_freshness_covers_headers_beside_the_source() {
    // Trace: no spec clause (test-harness behaviour; owner rule 2026-10-21, no file-system dependence).
    freshness_follows_content(false, "oracle-fresh-beside");
}

fn freshness_follows_content(include_dir: bool, tag: &str) {
    if skip_note::missing("cc") {
        skip_note::skipped("skipped: no C compiler");
        return;
    }
    let dir = crate::scratch::base().join(format!("{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("main.c"), "#include \"v.h\"\nint main(void) { return V; }\n").unwrap();
    std::fs::write(dir.join("v.h"), "#define V 1\n").unwrap();
    let out = dir.join("prog");

    assert!(compile(&dir, &out, include_dir));
    assert_eq!(exit_code(&out), 1);

    // Unchanged inputs: the program is kept (same file, not a rebuilt one).
    let first = std::fs::metadata(&out).unwrap().ino();
    assert!(compile(&dir, &out, include_dir));
    assert_eq!(std::fs::metadata(&out).unwrap().ino(), first, "rebuilt although no input changed");

    // Same-length edit of the header with its old modification time restored.
    let old = std::fs::metadata(dir.join("v.h")).unwrap().modified().unwrap();
    std::fs::write(dir.join("v.h"), "#define V 2\n").unwrap();
    std::fs::File::options().write(true).open(dir.join("v.h")).unwrap().set_modified(old - std::time::Duration::from_secs(3600)).unwrap();
    assert!(compile(&dir, &out, include_dir));
    assert_eq!(exit_code(&out), 2, "an edited header with an old modification time was taken as built");

    let _ = std::fs::remove_dir_all(&dir);
}

/// Sets the flag when dropped, so a panic on either side of the test still ends the other side.
struct SetOnDrop<'a>(&'a std::sync::atomic::AtomicBool);

impl Drop for SetOnDrop<'_> {
    fn drop(&mut self) {
        self.0.store(true, std::sync::atomic::Ordering::Release);
    }
}

/// A program another test is running is never rewritten. Nextest runs each test in a process of its
/// own, so one test can run a shared oracle (`target/test-oracles/<name>`) while another rebuilds it:
/// a compiler that writes the final name exposes it, open for writing, to `exec` (ETXTBSY, or a
/// half-written file). One thread starts the program in a loop while the other rebuilds it with a
/// changed header each round (the stamp is stale, so every round links). The rebuilds begin only after
/// the first start and go on until `MIN_OVERLAP` more starts have ended, within `MAX_ROUNDS`; no
/// start may fail, and every run must print a number the header named (a whole file). The program
/// prints the number, so no round can wrap in an exit status.
#[test]
fn a_program_being_run_is_never_rewritten_in_place() {
    // Trace: no spec clause (test-harness behaviour: a shared test program is replaced atomically).
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
    const MIN_ROUNDS: i32 = 40;
    const MAX_ROUNDS: i32 = 400;
    const MIN_OVERLAP: u32 = 5;
    if skip_note::missing("cc") {
        skip_note::skipped("skipped: no C compiler");
        return;
    }
    let dir = crate::scratch::base().join(format!("oracle-race-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("main.c"), "#include <stdio.h>\n#include \"v.h\"\nint main(void) { printf(\"%d\\n\", V); return 0; }\n").unwrap();
    std::fs::write(dir.join("v.h"), "#define V 1\n").unwrap();
    let out = dir.join("prog");
    assert!(compile(&dir, &out, false));
    let (first_start, first_start_ended) = std::sync::mpsc::channel::<()>();
    let builder_done = AtomicBool::new(false);
    let runner_done = AtomicBool::new(false);
    let starts = AtomicU32::new(0);
    let last = std::thread::scope(|s| {
        let runner = s.spawn(|| {
            let _end = SetOnDrop(&runner_done);
            let first_start = first_start;
            while !builder_done.load(Ordering::Acquire) {
                let res = Command::new(&out).output().unwrap_or_else(|e| panic!("starting the program while it is rebuilt: {e:?}"));
                let printed = String::from_utf8_lossy(&res.stdout).trim().parse::<i32>().unwrap_or(-1);
                assert!(res.status.success() && (1..=MAX_ROUNDS + 1).contains(&printed), "the program ended with {:?} printing {:?}: not a whole build", res.status, res.stdout);
                starts.fetch_add(1, Ordering::Release);
                let _ = first_start.send(());
            }
        });
        let _end = SetOnDrop(&builder_done);
        // Ends on the first completed start, or when the runner's panic drops its sender.
        let _ = first_start_ended.recv();
        let first = starts.load(Ordering::Acquire);
        let mut last = 1;
        for i in 2..=MAX_ROUNDS + 1 {
            if runner_done.load(Ordering::Acquire) {
                break;
            }
            std::fs::write(dir.join("v.h"), format!("#define V {i}\n")).unwrap();
            assert!(compile(&dir, &out, false));
            last = i;
            if i > MIN_ROUNDS && starts.load(Ordering::Acquire) - first >= MIN_OVERLAP {
                break;
            }
        }
        builder_done.store(true, Ordering::Release);
        runner.join().unwrap_or_else(|e| std::panic::resume_unwind(e));
        let overlap = starts.load(Ordering::Acquire) - first;
        assert!(overlap >= MIN_OVERLAP, "only {overlap} starts ended while the program was rebuilt {last} times");
        last
    });
    let res = Command::new(&out).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&res.stdout).trim(), last.to_string());
    let _ = std::fs::remove_dir_all(&dir);
}
