# PLANTS-BUILD-WHAT-IS-READ-4

Branch task/plants-build-what-is-read-4. Continues -3 (round-2 review: D-X.269 hand-added to the generated view).

Done: D-X.269 is now records/decisions/D-X/D-X.269.toml (tests: plants/tests.rs
xtask_gate_steps_read_what_the_gate_builds_for_them, a_copy_that_builds_no_products_holds_none). The body also states
the other misjudgement direction (review note 1). plan/07-decisions/x-implementation-decisions.md is restored to
the merge base; the train regenerates it. docs/plants.md cites D-X.269, which now exists in records/.

Checks on this head: `cargo xtask static` rc 0. The gate (affected --run) and plants (the -2 plants file; no
plant code changed in this leg) both rc 0.

Not redone: all code from -3. Open (review notes 2 and 3, not blocking, out of scope per ruling): the static-plant
WarnNoMsg->SURVIVED skip case in skips.rs; the warm/copy-1 assertion in a_copy_that_builds_no_products_holds_none.
Next step: none; land.
