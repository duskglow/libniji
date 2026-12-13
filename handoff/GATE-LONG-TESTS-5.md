# GATE-LONG-TESTS-5: GATE-LONG-TESTS-4's merged head, gated on a next with the #136 fix

Branch `task/gate-long-tests-5` (from `task/gate-long-tests-4` at 347cf075f, one merge of origin/next at cf4318454,
clean, no conflicts: e0a581e48). No new code. The change itself is `handoff/GATE-LONG-TESTS-4.md` (fork_map
workers hand their compile cache records back; decision D-X.270); earlier: `handoff/GATE-LONG-TESTS-3.md`.

## Jobs (keke, role n1, tree of e0a581e48)

- gate-long-tests-5-gate: direct gate green, 15 suites, 3328 passed, 0 failed, 291 ignored (not FULL). Known-red
  #136 (products-view trace) no longer shows up.
- gate-long-tests-5-plants: 4 of 4 CAUGHT (`handoff/GATE-LONG-TESTS-5-plants.txt`, the -4 plants file unchanged).
  The reviewer's blocker (workers dropping the cache, plant fork-map-records-dropped) is caught by
  header_check_cache_follows_the_form_probes_inputs.

## Open / next

- Land. The open items in `handoff/GATE-LONG-TESTS-4.md` (review notes ruled not blocking; pass 1's tail owed on
  the first CI gates after landing) still hold.
- Do not redo: the gate and plants above; the -4 and -3 work.
