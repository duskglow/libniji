# LOCALE-FILES-TRUST-7 handoff (verification leg: no code change from -6)

Branch task/locale-files-trust-7 (continues task/locale-files-trust-6). Role mei:~/w/s1.
Head: see handoff/reports/LOCALE-FILES-TRUST-7.json. Code is the -6 code (planner spread in xtask/src/bins.rs,
trust code approved at -5); this leg added only the plants file and the report.

## Done
- precheck on the inherited head: GREEN (long_lines health notes are on the already-reviewed trust code; not touched).
- plants (locale-files-trust-7-plants): 2 of 2 CAUGHT (spread-refuses, spread-not-tried).
- release-layout check (locale-files-trust-7-so, `NIJI_FULL_PROFILE=1 cargo xtask so`): `tool 2/2`, every mode at
  budget, "start-up first claim: held".
- gate: first run (locale-files-trust-7-gate) failed in niji-products text corpus tests with "the products are
  missing": my own concurrent `so` job rebuilt target/niji in the same tree. Not a code fault; rerun alone as
  locale-files-trust-7-gate2. Lesson: never run `so` and a gate on one role at the same time.

- gate2 also red (target/niji left without libc.a by the release-layout `so`); gate3 (`cargo xtask so` then the
  gate, alone) is GREEN.

## Do not redo
The trust code, the planner change, plants, the layout check.

## Next step
If gate2 is red, read ~/logs/locale-files-trust-7-gate2.log on mei (first FAIL line) and fix only that.
