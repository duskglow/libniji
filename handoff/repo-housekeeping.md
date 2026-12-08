# REPO-HOUSEKEEPING handoff

Branch task/repo-housekeeping, code head 8bf7f9f73 (this note and the report json come after it).

## Done (on task/repo-housekeeping)
1. The three `*_deep_nesting.rs` targets are `mod deep_nesting` inside existing targets: fnmatch ->
   fnmatch_differential.rs, regex -> regex_subpatterns.rs, wordexp -> wordexp_arith_lexer.rs. Test files in
   crates/core/tests: 157 -> 154 (three fewer test binaries). The 11 deep-nesting tests keep their names
   (now `deep_nesting::<name>`) and pass; the three host files pass (8, 7, 6 tests). The #[global_allocator]
   FailAlloc of the fnmatch and wordexp files moved with them (it only acts on a thread's armed plan).
   D-14.22/.23/.24, spec/behaviour/regex-nesting-depth.md and two comments now name the new homes.
3. Enum-niche style note: new "Style notes" section in CONTRIBUTING.md (no style section existed).
   Not measured here (no rustc on this host); the wording states the rule, not numbers.

## NOT done: clippy msrv 1.85 -> 1.95.0 (needs a ruling or its own story)
Raising msrv exposes many findings. `cargo clippy --fix` repaired 118 files (mechanical: chunks_exact ->
as_chunks, is_multiple_of, collapsible if) but does not converge in crates/rt ("errors present after
applying fixes", four passes, same list): about 34 sites in rt start.rs, unwind.rs, heap.rs, pthread_sync.rs,
thread.rs, tls.rs, sync.rs, one in mathtools/tables.rs (approx EULER_GAMMA), and the crates after rt were not
yet checked. These are hand edits to start-up and allocator code: not mechanical.
Everything done is on branch task/repo-housekeeping-msrv-wip (autofix commit 6de76d857 plus hand fixes of
mem and kernel). The mismatch warning stays until this lands.
Next step: check out that branch, hand-fix the rt list, re-run `cargo clippy --fix` + clippy until clean, then
gate and before/after counts for mem (find_u8/compare_u8) and rt.

## Decisions / open
- Whether to add `#![allow]`s instead of editing rt: not chosen (would hide the findings).
