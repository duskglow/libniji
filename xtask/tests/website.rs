//! WEBSITE-LIBNIJI-ORG: the libniji.org site generator (`website/build.py`) is checked by its Python suite,
//! `website/test_build.py`: the whole site builds from this tree with every page titled and every internal link and
//! anchor resolving, nothing loaded from another site, the checker catching each defect it exists for (a missing
//! file, anchor or title, an absolute or escaping link, a third-party script, an image without alt text), and the
//! Markdown renderer and link rewriting on what the repository's documents use. A document change that breaks a link
//! the site renders, or a change to the generator, is gated like code.
//!
//! Trace: no spec clause (project website).

use std::path::PathBuf;
use std::process::Command;

#[test]
fn website_suite_passes() {
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
    // Joined from parts: a change under website/ selects `cargo xtask website` (affected.rs), not every xtask test.
    let suite = repo.join("website").join("test_build.py");
    let out = Command::new("python3").arg("-I").arg(&suite).current_dir(&repo).output().expect("run python3 on website/test_build.py");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "website/test_build.py failed:\n{stderr}");
    let ran = stderr.lines().find_map(|l| l.strip_prefix("Ran ").and_then(|r| r.split(' ').next()).and_then(|n| n.parse::<u32>().ok()));
    assert!(ran.is_some_and(|n| n >= 20), "the suite ran {ran:?} tests (at least 20 expected):\n{stderr}");
}
