# AS-CHUNKS-ADOPT handoff

Branch: task/as-chunks-adopt (no code commits; only this handoff on top of origin/next f05720426)

## State
Not started: the brief's premise does not hold on next (flag #10236, challenge).
- origin/next (f05720426): clippy.toml has `msrv = "1.85"`, and neither Cargo.toml
  `[workspace.lints.clippy]` nor niji-boundary allows `chunks_exact_to_as_chunks`. At msrv 1.85
  clippy does not raise the lint, so on next there is nothing to adopt and no allow to remove.
- The allows, msrv 1.95.0 and the local allow on Auxv::iter exist only on task/clippy-msrv-195-2
  (head 87a1ce105, 245 files changed against next). That story is COMPLETE but has not landed (the
  CI line has been stopped since 13:25Z).
- The brief does not name a merge of that branch, and repeating its changes on next would conflict
  with it.

## Prep for the next run (from origin/task/clippy-msrv-195-2)
- `git grep -n chunks_exact` on that branch finds 125 text matches in 60 .rs files. The count
  includes chunks_exact_mut, comments and calls with a non-constant N; clippy reported 108 sites
  in 55 files. By crate: core 47, boundary 34, ld 20, legacy 11, rt 6, mem 3, kernel 3, abi 1.
- Already kept with a local allow and a stated reason: crates/kernel/src/auxv.rs:40 (Auxv::iter,
  +97 startup_instr_c). Commit 87a1ce105 put the rt start.rs program-header walks back on
  chunks_exact.

## Exact next step
Once CLIPPY-MSRV-195-2 lands on next, or a ruling allows branching from it: branch from next,
remove the workspace allow and run `cargo xtask clippy` to list the sites. Adopt as_chunks one
crate at a time, starting with the crates reached at start-up (rt, kernel, ld, boundary). For each
crate, count startup_instr_c and the dyn empty-main ratio before and after. Wherever as_chunks
costs more, keep chunks_exact with a local allow and a one-line reason.

## Do not redo
The start-up measurements from CLIPPY-MSRV-195-2 (Auxv::iter, start.rs) still hold; reuse them.
