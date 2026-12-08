# TRANSCRIPTS-SKIP-NO-ICONV handoff

Branch task/transcripts-skip-no-iconv (from origin/next 700e17998). Role mei s2.

## Premise, corrected (coordinator agreed, flags #9210/#9211)
- Stale as written: with target/niji, niji-test and product moved aside, `cargo test -p xtask --test transcripts`
  = 10 passed (every product test skips with its reason) and the whole `cargo test -p xtask --no-fail-fast` = rc 0
  (job transcripts-skip-no-iconv-noprod1). The iconv guard (test_link::usable, XTASK-STALE-PRODUCTS) already skipped.
- Real defect found: with STALE products (target/niji-test kept, target/niji gone, the role's state on 12-08),
  `the_committed_gencat_transcripts_hold` FAILED (ENOENT on every gencat transcript): its guard was is_file() only
  (job transcripts-skip-no-iconv-stale1).
- Real gap: in a gate, cargo hides a passing test's SKIPPED line, so a product the gate's build left out passed unseen.

## Decisions in force (D-X.197)
- xtask/tests/test_link: `built` (test links, via usable) and `built_program` (target/niji programs) call `absent`:
  SKIPPED: <why> outside a gate; panic when NIJI_PRODUCTS_BUILT is set and non-empty.
- The gate sets NIJI_PRODUCTS_BUILT=1 (xtask nextest::PRODUCTS_BUILT): affected.rs `xtask_test_step` on steps after
  the products build (removed on the others); main.rs `workspace_tests` (cargo xtask test, after so::run_so) through
  nextest::run_adding. Crate tests ignore it.
- Every xtask test that runs a product uses the guard: transcripts.rs (iconv, gencat, shipped ldconfig/localedef x4),
  tz_tools.rs link().
- Proof tests: transcripts.rs a_missing_product_skips_outside_a_gate_and_fails_inside_one (child process, both guard
  kinds, var on/off); affected xtask_steps_after_the_products_build_say_the_products_are_built.

## Not covered by a plant (say so in the hand-back)
- main.rs workspace_tests' variable (the escalated FULL `cargo xtask test` path): a plant would need a FULL gate.

## Jobs (mei)
- noprod1, stale1: premise evidence (before the change). quick1: change on stale products (gencat skips; var -> fails).
- precheck1, plants1 (handoff/TRANSCRIPTS-SKIP-NO-ICONV-plants.txt), then gate1 = affected --run --base origin/next.

## Results on b9553c59a (code head)
- precheck1 GREEN (35 checks). plants1: 7 CAUGHT, 0 SURVIVED (gate-planted-skip through `affected --only xtask --run`).
- gate1 (affected --run, Direct; main.rs/nextest.rs hand FULL to the train): 9 suites ok, 759 tests, SKIPPED lines 0.
  Its target/affected.log: step "xtask tests on the fresh products" after "products (cargo xtask so)" ran all 12
  transcripts tests ok (the_committed_iconv/gencat/ldconfig, every_name_iconv_lists_converts, the_shipped_* ...).

## Next step
Only the hand-back remains: precheck2 (--jobs gate1,plants1 --head <final sha>), handback-check, hand back.
