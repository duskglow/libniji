# PLANTS-BUILD-WHAT-IS-READ (handoff, leg 2: final)

Branch `task/plants-build-what-is-read`, code head 1c4b01ad4 (the handoff commit sits on top). Role keke r1.

## Premise check (leg 1)
On next, `cargo xtask plants` already built products only in copies where a plant reads them (PLANTS-PRODUCTS-ONCE).
The GATE-CI-OVERLAP plants runs built nothing (`products: 0 of 7 plants read them`). The 387 s and 574 s figures came
from the EBC-CONST-LITERALS(-2) runs. There, `cargo xtask measure-sites` (a check of `static`) was judged "may read"
because plants knew only a hand list of xtask commands, so each of those mutants rebuilt the products.

## Done
- `affected/run.rs`: `PRODUCTS_XTASK_CMDS` + `xtask_step_reads_products`, which `needs_products` now uses (same result).
  `xtask_step_reads_none(words, file)`: `static`, an XTASK_AUDITS command, or a check of static run by name with no
  argument, where main.rs dispatches the name to the function its module registers in STATIC_CHECKS.
- `plants/judge.rs simple_uses`: `cargo xtask <c>` is judged by that rule (one rule, shared with affected).
- A copy whose plants read no products builds and holds none. A command misjudged as reading none fails its baseline,
  and that is an error with a hint naming the judgement, never a SURVIVED. Test `a_copy_that_builds_no_products_holds_none`.
- Test `xtask_gate_steps_read_what_the_gate_builds_for_them` (fake tree and the real one).
- Plants: handoff/PLANTS-BUILD-WHAT-IS-READ-plants.txt, 4 of 4 CAUGHT (plants2). In the first run (plants),
  pbr-layout-check-dropped SURVIVED: its command ran only the judge test. It now runs
  `layout_manifest_names_select_the_layout_check`, the affected test that asserts the gate builds products for layout-check.

## Jobs (keke)
gate3 (7453df24f, rc 0), plants (7453df24f: 3 CAUGHT, 1 SURVIVED, fixed), plants2 (1c4b01ad4: 4/4 CAUGHT),
time-after (1c4b01ad4), time-before (146fbb451, the merge base). Scripts: scratch timing.sh / timing-before.sh,
plants files A.txt (the 4 EBC-CONST-LITERALS-2 plants) and B.txt (doctest-reads: the revert-const mutation under
`cargo test --doc -p niji-kernel kpath`, which reads products before and after). The original doctest-cause plant's
mutation was no longer recoverable, so B is a stand-in.

## Results
See the report json (`impact`, `informational`). A after: 599 s cold (the warm copy was busy), 4 CAUGHT, no products built.
A before: 1141 s (--cold; 2 copies), 4 CAUGHT, products built (596 s) and rebuilt with revert-const (382 s).
B after: 1110 s (8 CPUs), B before: 926 s (12 CPUs), SURVIVED both, products built and rebuilt both times (unchanged path; `cargo xtask so` took 666 s and 529 s).

## Left
- r1 was resynced to the head after time-before.
- Not done here: a doctest rule. `cargo test --doc` is still judged "may read", because affected has no doctest rule to reuse.

## Hand-back state (leg 2): INCOMPLETE, precheck red
`ops handback-check --head a2fc6bcc6` is red: next moved `xtask/src/affected/run.rs` (+345/-56, GATE-PASS2-PRODUCTS-ONLY-2,
"Derive the products waits from what each step reads and writes") since the merge base 146fbb451, so gate3 and plants2
count as stale. `git merge-tree` with origin/next is clean and next's `needs_products` is unchanged. My brief names no
merge, so I did not merge. Exact next step: merge origin/next (needs the dispatcher's or brief's word), check that next's
products-waits code does not keep its own list of the xtask steps that read products (if it does, have it use
`PRODUCTS_XTASK_CMDS` / `xtask_step_reads_products`: one rule), then sync r1, rerun the gate and plants under new labels, and run handback-check.
