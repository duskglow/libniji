# HOT-TEXT-COUNTS-ON-PASS-3: verification leg (no code change)

Branch `task/hot-text-counts-on-pass-3` (stacks on `task/hot-text-counts-on-pass-2`; that leg's note
`handoff/hot-text-counts-on-pass-2.md` and the first leg's `handoff/hot-text-counts-on-pass.md` are the record).
Role keke:~/w/r3 (AMD EPYC 7551, Zen 1). Code last changed in bfd6ed9c0; this leg adds only handoff files.

## What this leg did
* Step 0 on the inherited head d42ec349a: `cargo xtask clippy` rc 0 (the only warning is the pre-existing MSRV
  mismatch between clippy.toml and Cargo.toml), `cargo xtask static` rc 0.
* Rulings #9998 and #9999 were already in (dbdbf4b13, bfd6ed9c0): nothing to implement.
* Gate `hot-text-counts-on-pass-3-gate2` (role synced with `--base origin/next`, so it selects the whole stacked
  change: 7 code files): rc 0, 18 suites, 2534 passed, 0 failed, 3 ignored, 0 SKIPPED. WARN lines: 3, the same as
  on shiki: fork child fast 715 of 715, startup-only fast 345 of 345, window bin 0 63916 of 64512 (headroom 596).
  The premise's bound prints on a pass: init_dynamic_empty_main instruction bound 15470 of 15757 (headroom 287,
  1.82%) on this host; the exact ratchet rows print `(at its ratchet)`.
* Plants `hot-text-counts-on-pass-3-plants` (`handoff/HOT-TEXT-COUNTS-ON-PASS-3-plants.txt`): 3 of 3 CAUGHT.

## What not to redo
* The first gate, `hot-text-counts-on-pass-3-gate`, selected 0 suites: the role was synced with
  `--base origin/task/hot-text-counts-on-pass-2`, and that branch equals this leg's code, so the change list was
  empty. A stacked leg without its own code change has to sync against origin/next for its gate to cover anything.

## Open
* Ruling #10070: TRUE_RATIO 345 and FORK_RATIO 715 (fast) WARN on every run at 0 headroom (shiki and keke both).
  Recommendation unchanged: if they were set to the measured ratio on purpose, mark them exact (`=`).
* Next step: none for this story; land it after HOT-TEXT-COUNTS-ON-PASS-2's branch (this branch contains it).
