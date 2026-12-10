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

## Open / next step (CLIPPY-MSRV-195)
- Follow-up story: adopt `as_chunks` at the 108 sites, crate by crate, remove the two allows; check counts for
  memref/hot/startup rows (ld and boundary have start-up paths). Sites list: mei:~/work/CLIPPY-MSRV-195/chunks.txt.
- Do not redo: rt hand fixes; the WIP re-application.

## CLIPPY-MSRV-195-2 (branch task/clippy-msrv-195-2, role keke:~/w/n1)
Base for every A/B: a copy of next 611a2680a in keke:~/work/CLIPPY-MSRV-195-2/base; logs in ~/logs/clippy-msrv-195-2-*.log.

- Step 0: clippy and static clean on the inherited head bb679f1da.
- Start-up regression found and explained: startup_instr_c 2236 (next) -> 2334 (head bb679f1da), 5 counted runs,
  over its limit 2237 (bench/instr_limits.tsv). A gdb single-step trace of the static "true" child (2269 vs 2366
  steps) put the whole difference in the auxv lookups: the hand rewrite of `Auxv::iter` (crates/kernel/src/auxv.rs)
  to `as_chunks::<2>().0.iter().map(..)` walks slower than `chunks_exact(2)` + slice pattern. Restored with a local
  `#[allow(clippy::chunks_exact_to_as_chunks)]` and the reason (commit 10d9a8b6b).
- After that fix (ab2, 5 counted runs each side): startup_instr_c/setloc/wctype equal to next, printf +3;
  117 memref rows within 0.5 instr (the 18 "higher" cells of the --runs 1 run were not reproduced);
  cbench_hot within 3 instr of next where glibc's own column moved +12..+26 between the two trees (the rows are
  environment-sized); startup_kinstr_c (user+kernel) moves +-800 run to run for glibc too: noise.
- hot_text_products: every page-fault COUNT equal; dynamic empty main 137514 -> 137523 (+9). The rt start.rs
  program-header walks (`as_chunks::<PHDR_WORDS>`) were the remaining start-up edit: restored to next's form
  (commit 87a1ce105; the workspace allow covers them). Final-head numbers: see the report json.

## EXACT NEXT STEP
- Land this (train). Then the follow-up story: adopt `as_chunks` at the remaining `chunks_exact` sites crate by
  crate and drop the two allows, counting start-up first: Auxv::iter and rt start.rs measured costlier here.
- Do not redo: the auxv trace (above); rt let-chain / is_multiple_of edits are cost-free (const divisors).
