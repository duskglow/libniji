# PLANTS-BUILD-WHAT-IS-READ (handoff; leg 3 = PLANTS-BUILD-WHAT-IS-READ-2)

Branch `task/plants-build-what-is-read-2` (from `task/plants-build-what-is-read`, merged with origin/next). Role keke n2.
Head: code 1da0c9a90 (gate plants-build-what-is-read-2-gate rc 0; plants plants-build-what-is-read-2-plants2 7/7 CAUGHT, keke); the report commit sits on top.

## What the story does
- `affected/run.rs`: `PRODUCTS_XTASK_CMDS` + `xtask_step_reads_products` (used by `needs_products`), and
  `xtask_step_reads_none(words, file)`: `static`, an XTASK_AUDITS command, or one check of static run by name with no
  argument that main.rs dispatches to the function its module registers in STATIC_CHECKS.
- `plants/judge.rs simple_uses`: `cargo xtask <c>` is judged by that rule (one rule, shared with affected).
- A copy whose plants read no products builds and holds none; a baseline that fails there is an error with a hint,
  never a SURVIVED (`a_copy_that_builds_no_products_holds_none`).

## Leg 3 (this run)
- Merged origin/next. Next's `cmd_need` (GATE-PASS2-PRODUCTS-ONLY-2) is not a second "reads products" list: it says
  what a step waits for before it may run beside others (Nothing / Products / Builds / Tail). It stays separate.
- The SURVIVED of pbr-layout-check-dropped (job plants-build-what-is-read-plants): the plant's first command ran the
  judge test only. In the judge, `layout-check` is not a static check that main.rs dispatches to its STATIC_CHECKS
  function, so `xtask_step_reads_none` stays false with or without the mutant. The plant breaks affected's
  `needs_products` only, which the judge test does not exercise. So the plant was aimed at the wrong test. There was
  no hole in the rule. Its command now runs `layout_manifest_names_select_the_layout_check`, which asserts
  `needs_products` for layout-check: CAUGHT in plants2 (leg 2) and again on the merged head (this leg).
- Found: `cargo xtask static` judged "reads none" still reads products when they exist: `align` (libc.so.6) and
  `partial-write` (libm.so.6 built from this tree). Without products they passed with a plain note, so a plant only
  they could catch would SURVIVE in a products-less copy with no reason given. They now print
  `SKIPPED <check>: <reason>` (`skip_line::line`, the writer beside the one parser). plants reads such a pass as
  "skipped under the mutant" (plants/skips.rs, D-X.250). No existing plant runs static against those two modules.
  The other static-check modules that name target/niji (`measure-sites`, `remap`, `layout`, ...) do not read products in their
  static check (read; checked by hand, not by a test).

## Not done / open
- A doctest rule: `cargo test --doc` is still judged "may read" (affected has no doctest rule to reuse).
- No test enforces that a future static check reading products prints a skip line (a source scan would need an
  allow-list of modules that only mention target/niji in docs). Candidate follow-up if more such checks appear.
- The merge commit has no Co-Authored-By trailer (default merge message); amending would need a force-push.

## Exact next step
None for this story if the gate and plants of this leg are green: land it.

## Leg 4 (PLANTS-BUILD-WHAT-IS-READ-3)
- Review R1 blockers fixed: docs/plants.md section "Which commands rebuild the products" now states the static/audit/named-check rule and the align/partial-write skip lines; D-X.269 added; baseline_plants has its doc comment back; the hint no longer says a SURVIVED never happens.
- Doc and comment/string change only: no new plant. Gate plants-build-what-is-read-3-gate rc 0; clippy and static clean on keke n2.
- Not done (review notes, not blocking): second text parser of main.rs dispatch arms vs build.rs; test comment lists.
