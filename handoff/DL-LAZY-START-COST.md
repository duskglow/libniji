# DL-LAZY-START-COST handoff (leg 2, final)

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
value and description columns; fixed in d70135bcd).
RUNNING on d70135bcd (started 16:29Z, synced clean): dl-lazy-start-cost-plants2 (RAM dir
/dev/shm/claude-dlsc/plants2/run) and dl-lazy-start-cost-gate6 (~/work/DL-LAZY-START-COST/gate.sh: affected --run,
NIJI_FULL_PROFILE=1 so, NIJI_FULL_PROFILE=1 nextest --test hot_text_products).

## Exact next step (leg 3)
1. `ssh keke '~/bin/jobwait --max 570 dl-lazy-start-cost-plants2 dl-lazy-start-cost-gate6'` (repeat while exit 3).
   Plants: `lazy-per-entry` must be CAUGHT (`grep -E "CAUGHT|SURVIVED|BASELINE" ~/logs/dl-lazy-start-cost-plants2.log`).
   If it survives, the +5 margin is too wide for this plant's cost: read its measured ratio and either tighten or
   make the plant per-entry costlier (it must model the removed check, not be a strawman).
   Gate: `grep -E "^ *[0-9.]+s +(ok|FAIL)|dynamic empty main, (fast|release)" ~/logs/dl-lazy-start-cost-gate6.log`;
   the release ratio must be <= 12278 and the fast <= 13467 (measured 12273 / 13462).
2. `cargo xtask precheck --jobs dl-lazy-start-cost-gate6,dl-lazy-start-cost-plants2 --head <final sha>` on keke
   (~/w/n1, synced). Fix any red it names.
3. handoff/reports/DL-LAZY-START-COST.json: set `jobs` to gate6/plants2/counts11/skl/ratio and `head`; push;
   `ops handback-check`; hand-back first line COMPLETE: with JOBS: dl-lazy-start-cost-gate6,
   dl-lazy-start-cost-plants2, dl-lazy-start-cost-counts11, dl-lazy-start-cost-skl.

## Open
- None for the code. The `*` row of DYN_START_RATIO and the Skylake-SP / Haswell-EP rows were not tightened (not
  measured by the test on those hosts in this story).
