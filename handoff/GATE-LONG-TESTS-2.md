# GATE-LONG-TESTS-2: the two blocking review items of CR-GATE-LONG-TESTS-R1

Branch `task/gate-long-tests-2` (on `task/gate-long-tests`; lands as one change). The head is in
`handoff/reports/GATE-LONG-TESTS-2.json`. Decisions: D-X.258 (updated), D-X.171 (its test pointer). The rest of the
story (what was split, measured before/after) is `handoff/GATE-LONG-TESTS.md`; its coverage-test lines are superseded here.

## What changed

1. **The coverage test is cheap.** `spec/tools/header_check.py`: `shard_pick(keys, shard)` is the one function
   that chooses a part's units (key: position) and slice modules' problems (key: `problems_part` if the module names
   one, else position among them); `run_part` puts a part's results back at their units; `problem_modules` returns
   the whole selection and the part's. `--shard-self-test N` (no compiler, 0.4 s) checks for N parts: every unit and
   module in exactly one part, results at their own units (sizes 0..3N+1), a pinned module's part is its
   `problems_part` and does not move when the list is reversed or loses a module. `header_check_shards_cover_the_whole_run`
   runs it, asserts form is in part 4, refuses `--shard 2/2`, and makes one compiling run (below). Alone: 9.8 s
   (job gate-long-tests-2-alone2, final code, host load 5; 19.5 s at load 30-56), against 164.7 s before (7 full runs,
   cache off). Not in a priority filter (well under a minute). Gate: gate-long-tests-2-gate; plants: 6 of 6 CAUGHT
   (gate-long-tests-2-plants, `handoff/GATE-LONG-TESTS-2.plants`).
2. **D-X.171 names the test that runs form.** `form.py` sets `problems_part = 4`: it runs in
   `network_headers_pass_header_check_shard_4` whatever modules are added; the record names shard_4 and says so;
   the coverage test fails if form's part ever differs from `FORM_PART`.
3. Review notes done: `--only` with `--shard` (note 6): the empty-selection failure is now the whole run's (a part
   with none of the units passes; one `--only ^levels$ --shard 999/1000` run proves it, ~11 s). Readability (notes
   2, 3): the split locale tests' docs describe their helpers (`charmaps_compile_like_the_reference`,
   `ctype_numbers_and_root_order`, `root_collation_against_en_us`), the bare block and the constant `of` parameters
   are gone.

## Tried and dropped (do not redo)

Keying modules by the CRC-32 of their name (fixed parts, no pin): the shard tests measured 37 / **205** / 101 / 74 /
136 / 40 s alone (host load 30-56), against a 115 s longest part with the round robin. Per-module CPU (alone, `--only`
the module's title, set-up 10.6 s CPU subtracted): form 404, s13.d/d0 (macro order) 272, s13.d/e0 (cxx linkage) 247,
h2ph 39, every other titled module under 2. The round robin by position puts the four in four parts; the hash did not
(and could not be balanced except by luck). Pinning one module keeps the measured assignment.

## Open / next

- Review notes not done (not blocking): note 1, six shards at full `cpu_budget()` width start together at priority
  95 (oversubscription; check the CI pass-1 log, consider `--jobs` slot/N); note 4b, no plant reaches the collation
  stretch `+1` (dropping it would skip 2 boundary pairs and no assertion would see it: needs a coverage check of
  the stretches first); note 5, the collation corpus in a part of its own would balance the three parts.
- The shard parts are bounded by form (part 4) and d0 (part 1): the lever is inside those modules (serial compiles).
- Owed with CI: the first CI pass-1 log after landing (priority-95 SLOW lines first).
