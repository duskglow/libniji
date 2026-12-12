# PLANTS-BUILD-WHAT-IS-READ (handoff, leg 1)

Branch `task/plants-build-what-is-read`, head 7453df24f (code), role keke r1.

## Premise check
On next, `cargo xtask plants` already builds products only in copies where a plant reads them (PLANTS-PRODUCTS-ONCE).
The GATE-CI-OVERLAP plants runs (labels gate-ci-overlap-plants2 and plants3) logged `products: 0 of 7 plants read them ... built in 0 of 2 copies`,
so they built nothing. The 387 s and 574 s figures match the EBC-CONST-LITERALS(-2) runs instead. There, `cargo xtask measure-sites`
(a check of `static`) was judged "may read" because plants knew only a hand list of xtask commands. Those plants
rebuilt the products with each mutant (387 to 491 s). The `cargo test --doc` plant is still judged "may read" (affected has no doctest rule).

## Done
- `affected/run.rs`: `PRODUCTS_XTASK_CMDS` (symgap, layout-check, native, rust-dylib). `needs_products` now
  reads its xtask commands through it, with the same result. `xtask_step_reads_none(words, file)` says true for `static`, an XTASK_AUDITS
  command, or a check of static run by name with no argument. The check-by-name case also requires main.rs to dispatch the name to the very function
  its module registers in STATIC_CHECKS (so `long-sweeps` and `records`, whose names match checks but dispatch elsewhere, may read).
- `plants/judge.rs simple_uses`: `cargo xtask <c>` uses that rule.
- A copy that builds no products holds none. A warm copy is pruned to the cargo cache (`prune_to_cargo_cache`), so
  a misjudged command fails its baseline: an error with a hint naming the judgement. A put-aside guard I first added was redundant and was
  removed. Test `a_copy_that_builds_no_products_holds_none` (cold and warm, with a stale set planted in the warm copy).
- Tests: `xtask_gate_steps_read_what_the_gate_builds_for_them` (fake tree and the real tree).
- Plants file: handoff/PLANTS-BUILD-WHAT-IS-READ-plants.txt (4 plants).

## Jobs
- plants-build-what-is-read-gate (rc 101: build.rs refused the declaration text in a test string; fixed) and
  plants-build-what-is-read-gate2 (red: the put-aside test; the guard was dropped): both SUPERSEDED.
- plants-build-what-is-read-gate3 and plants-build-what-is-read-plants: started on 7453df24f, keke. Wait: `~/bin/jobwait <label>`.

## Exact next step
1. Wait for gate3 and plants (above); fix what they find.
2. Timing (brief item 3) and the verdict check (item 2): `~/work/PLANTS-BUILD-WHAT-IS-READ/timing.sh` on keke (copy in
   the scratch dir) splits handoff/EBC-CONST-LITERALS-2-plants.txt into A (revert-const and the 3 matcher plants: no
   products after) and B (doctest-cause: reads them). Run it as a job on r1 at this head:
   `jobrun plants-build-what-is-read-time-after plants -- sh -c "sh ~/work/PLANTS-BUILD-WHAT-IS-READ/timing.sh after"`.
   Then sync r1 with a clean worktree at the merge base and run it as `... time-before ... before`. Resync the head afterwards.
   Compare the `TIMING` lines and every plant's verdict (before: revert-const CAUGHT, 3 matchers CAUGHT, doctest-cause SURVIVED, from the 12-11 log).
3. Write the report json (impact: the A wall before/after) and hand back with JOBS: gate3, plants, time-before, time-after.

## Not to redo
The premise digging above. Do not add a doctest rule here: affected has none to reuse (a separate story if wanted).
