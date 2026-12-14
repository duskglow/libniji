# DL-LAZY-START-COST handoff (leg 3, final)

Branch task/dl-lazy-start-cost, merge base 567155013 (origin/next). Final head: see `git log -1` (code head 4de94151b).

## What changed
- crates/ld/src/reloc.rs: pass 1 is the code of 451aaee3d again (`pass1` / `pass1_entries`, one entry loop, no lazy
  code; `const LAZY = false`). `relocate_first` decides lazy binding once per object, only after pass 1 failed:
  `Err(Undefined) if binds_lazily(&o)` -> `#[cold] pass1_lazy`, which sets up its own walk (RELA + JMPREL, not RELR:
  RELR adds to the word in place) and runs `pass1_entries::<.., LAZY = true>`. That copy sends an entry's error to
  `unresolved_slot` and goes on. Re-writing RELA entries is idempotent (B + A, S + A, IFUNC deferral).
  Pass 2 (`relocate_deferred`): `pass2_walk` + `while let Err(e) = walk { unresolved_slot(rs.clone())? }`.
  `unresolved_slot` takes a copy of the iterator (`Relas::just_read` decodes the entry it stopped on).
- crates/ld/src/elf.rs: `Relas::just_read`; `Clone` by hand (the derive asked `A: Clone`).
- xtask/src/startpair.rs: `startup_kinstr_c split (medians): user .. kernel ..`, and a note that its programs are
  static (so a dynamic start-up change never shows there; leg 1).
- crates/core/tests/data/hot_text_bounds.tsv: DYN_START_RATIO Zen 1 row 13969/12803 -> 13467/12278 (measured
  13462/12273 + 5), with history.

## Counts (kit execcount, ASLR off, min of 101 x 2 rounds, exact; ~/work/DL-LAZY-START-COST/counts.sh)
Zen 1 (keke, counts11): base 451aaee3d / head 40f3a29e1 / ctl (next, same recipe) / fix 1c4314e7b
- pie0 114281 / (114444+38) / 114450 / 114116   fix - base -165
- pie3 174498 / - / 174725 / 174337             fix - base -161
- time 122232 / - / 122404 / 122072             fix - base -160
Skylake-SP (mei, dl-lazy-start-cost-skl): base / head / ctl / fix
- pie0 114725 / 114926 / 114894 / 114560 (-165); pie3 175107 / 175366 / 175334 / 174946 (-161);
  time 122647 / 122851 / 122819 / 122487 (-160). head - base reproduces #149 (+201 / +259 / +204).
Faults unchanged within each class (pie0 44, pie3 59, time 47 on Zen 1).
Variants tried (Zen 1, pie0 vs ctl 114412 in their run): walk + resume with &rs to the cold fn +508; rs copied +430;
LAZY const with a walk fn and the decision in pass1 +233 (vs base +59, ~20 per object). Only pass1 left exactly as
451aaee3d with the decision in its caller got under base. ld.so pass1 bytes: base 9901, ctl 10551, fix 9987.
Why fix < base: not analysed (next's other start-up changes are not in reloc.rs); treat -160 as measured, not explained.

## Jobs (keke unless named)
counts6, counts8..11 (Zen 1 counts), ratio (test ratios), dl-lazy-start-cost-skl (mei). Killed or superseded:
gate, gate2, gate3, gate5 (on a tsv with a lost tab), plants (baseline failed on that same tsv: my edit joined the
value and description columns; fixed in d70135bcd), gate6.
- plants2 (on d70135bcd; the plant's file and code unchanged since): lazy-per-entry CAUGHT by
  init_dynamic_empty_main_stays_within_its_instruction_bound (fast: 136927 user instructions with the plant against
  128996 without; bound 13467/10000 of 95828). Results: handoff/DL-LAZY-START-COST-plants.txt.
- gate6 (on d70135bcd) was red on two things. (1) static lab-names: the Zen 1 row's history named the host; fixed in
  7032a58ac. (2) xtask `plants::tests::every_build_of_a_run_gets_one_build_tag` failed with `warm run 1: ""`. In the
  same test process the log says "warm copy .../warm/copy-1 is busy (another run holds its lock); a cold copy instead",
  so copy 2 did not restore copy 1's baseline. This story does not touch that code (xtask/src/plants), and it is the
  test's first failure in keke's logs. Reported as INFORMATIONAL.
- gate7 (on 7032a58ac, synced clean; same gate.sh: affected --run, then NIJI_FULL_PROFILE=1 so + hot_text_products).

## Exact next step
None if gate7 and precheck are green. If gate7 is red only on the plants-test race above, that is the informational
item. If it is red on anything else, fix that.

## Open
- None for the code. The `*` row of DYN_START_RATIO and the Skylake-SP / Haswell-EP rows were not tightened (not
  measured by the test on those hosts in this story).
