# CLIPPY-MSRV-195 handoff

Branch task/clippy-msrv-195 (from origin/next 611a2680a). Role mei:~/w/s4.

## Done
- The housekeeping WIP (task/repo-housekeeping-msrv-wip) was already an ancestor of next; 6904596de had reverted
  its code. A merge of next into the WIP would have kept that revert, so the WIP edits went back on next as a
  reverse of 6904596de (commit 1; one conflict in xtask bench.rs, resolved to the current code as a let chain).
- clippy.toml msrv = "1.95.0" (Cargo.toml rust-version 1.95.0): the per-crate config warning of #9093 is gone.
- crates/rt by hand (32 findings): collapsible if -> let chains (heap, pthread_sync, sync), `%` -> `is_multiple_of`
  (heap, thread, tls; most are const asserts), `chunks_exact` -> `as_chunks` in start.rs (program-header walks; the
  closures take `&[u64; PHDR_WORDS]`; `program_words` loses a `try_into` that could not fail) and unwind.rs.
- Then `cargo clippy --fix ... -- -A clippy::chunks_exact_to_as_chunks` converged: 115 files (let chains,
  is_multiple_of). By hand: `Vec::pop_if` in xtask/src/policy.rs, `f64::consts::EULER_GAMMA` in a mathtools test.
- `chunks_exact_to_as_chunks = "allow"` in [workspace.lints.clippy] and niji-boundary's [lints.clippy], with
  the reason. 108 sites in 55 files (ld/elf.rs 7, ld/boot.rs 6, core/iconv/fast.rs 5, ...); the autofix does not
  compile where a chunk is passed through `try_into` (the reason `--fix` never converged before).
- No plants: lint-only edits (no behaviour change intended), as the brief allows.

## Counts
See the report json (`impact`) and the hand-back; baseline on next 611a2680a in ~/work/CLIPPY-MSRV-195/base on mei,
after in ~/work/CLIPPY-MSRV-195/after.

## Open / next step
- Follow-up story: adopt `as_chunks` at the 108 sites, crate by crate, remove the two allows; check counts for
  memref/hot/startup rows (ld and boundary have start-up paths). Sites list: mei:~/work/CLIPPY-MSRV-195/chunks.txt.
- Do not redo: rt hand fixes; the WIP re-application.
