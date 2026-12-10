# GENERATOR-RULINGS-ROWS handoff (continued by GENERATOR-RULINGS-ROWS-2)

Branch task/generator-rulings-rows-2 (continues task/generator-rulings-rows); rows commit f0e33fcd8, base origin/next 0f20730ba.

- Done: three rows in plan/headers-generator-rulings.tsv: chain SL-HEADERS-UNSHIPPED-REST; files xtask/src/headers.rs,
  xtask/src/headers/functions.rs, xtask/src/headers/typedefs.rs; ruling "review #8492 (2026-11-25), #8536" (per ruling #10107).
  All three paths exist on origin/next 0f20730ba.
- -2 run (mei:~/w/s2): static 0, clippy 0, direct gate generator-rulings-rows-2-gate rc 0 (827 tests passed), precheck on the final head
  (see report). The earlier keke label generator-rulings-rows-gate is superseded (older head).
- Plants: none; the change is data rows only (no code behaviour); the slice-contract check reading them already has its own plants.
- Not to redo: the rows; the path check.
- Next step: land.
