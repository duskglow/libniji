# RANDOM-SEQUENCE-STOCK (re-scoped by the owner's ruling): hand-off

Branch `task/random-sequence-stock`, based on `origin/next` 651153969. Head: the commit that adds this note.

## What landed on the branch

One differences fragment, `docs/differences.d/behaviour/rand-random-srandom-initstate-setstate-and-the-random-r.md`
(order 3270), citing OD-13, spec/ERRATA.md E5, D-9.3 and D-9.4. It names what is deterministic in libniji
(fixed per seed and state size across versions, default seed 1, seed 0 as seed 1, range), what differs from the
reference (the values, the state layout) and what matches (`rand_r`, `drand48`). No compat option; the reason is in
the row. `cargo xtask records-gen` renders it (row 344 of the view).

## Decisions in force

* OWNER RULING 2026-12-08: OD-13 stands. libniji keeps its own generator. Do not change it to match the reference.
* The premise said no record covered the difference. Wrong: OD-13, ERRATA E5 and D-9.3 did; only the differences
  row was missing (challenge #9329).

## Withdrawn work (not in the repository)

Before the ruling arrived I wrote a reference-compatible generator and committed it locally. The commit was never
pushed, and I dropped it from the branch (mixed reset, no `--hard`). The patch is kept outside the tree in the
run's scratch directory as evidence. A Python model of it matched all 240 stock rows of the probe table. Do not redo
it unless the owner reverses OD-13.

## Open questions

* spec/ERRATA.md E5 says programs relying on the `rand_r()` sequence get different values. A black-box probe (8 seeds,
  1,000 values each) shows libniji's `rand_r` formula gives the reference's sequence, so E5's `rand_r` mention is
  stale. Not edited (out of this re-scoped story).

## Next step

None for this story: land the fragment.
