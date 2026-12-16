# HEAP-PARK-RELEASE handoff (leg 7: bound set by owner ruling; HEAP-PARK-RELEASE-4)

Branch `task/heap-park-release-5` (continues -4). Role shiki:~/w/sh4. See "Leg 11" at the end for the current state.
Code head 6cc2363dc (unchanged in this leg); later commits: handoff, reports, plants results.

## Decisions in force
- Rulings #13082, #13117, #13121 (option a), #13155 (land after the layout fix; the all-instructions excess
  and the block-precise frontier go to P3). Challenge #13159 (this leg) waits for its answer.
- Design (D-3.33): at park, after `drop_large` and `collect`, `Heap::cool(k, keep_empty * SLAB)` keeps each
  empty current slab current, in class order, while the bytes below the touched frontiers fit in the budget;
  other empty ones go to the shard; one with live blocks is retired and listed. Only a shard's pool head is
  `PARKED_WARM`; `trim` cools every warm cache. `park_cache` and `cool` are `#[cold] #[inline(never)]`.
- `live_bits` counts only the searched words, `K_END`.

## Start-up fault red: §9 numbers (mei, fast products, merge base 08de4d432 and head built on the same role)
| | base | head 6cc2363dc |
|---|---|---|
| `.text`+`.plt` end | 0x3eef60 | 0x3efd20 (+3,520 B) |
| `.niji_ro_lead` | 0x3ef000, 0x1000 | 0x3f0000, 0 |
| `.startup_ro` | 0x3f0000 | 0x3f0000 (does not move) |
| dynamic `true` faults (bound 47) | 47 | 48 (reproduced this leg) |
- Of the +3,520 B, the heap's new code is ~2.2 kB (`Heap::cool` 1,675, `park_cache` 534), both already cold
  and absent from layout-bins.tsv. The rest is rustc inlining churn in code this story does not touch
  (locale `candidates` +3,653 / `find_named` -3,227, cursors, stdio `fopen`).
- hot-text.signatures differ in modes this change does not touch: `process::getenv` from never run (inlined;
  base bin 7) to run in every mode incl. `true` (outlined; head bin 0, 265 B); `spawn::fork_locks`,
  `after_fork_child`, `iconv::codec_named` also moved. No heap symbol in the signature diff.
- The base has 160 B of slack below the ro_lead page; 2.2 kB of cold code cannot fit there, and nothing placed
  inside `.text` holds it. Per ruling #4347 this is LAYOUT-JITTER; no bound change, no section moves.

## Numbers carried (leg 5, mei; cbench_malloc thread_churn, per create+join pair)
User instr: base 5,277; head 13,895; glibc 15,597. All instr: 83,972 / 92,528 / 80,348.
8-thread burst Private_Dirty after exit: base ~950 kB, head 592-768 kB, glibc 292 kB.

## Jobs (code head 6cc2363dc, mei)
heap-park-release-2-final2 (clippy 0, static 0, gate: only the hot_text red), heap-park-release-2-plants-4
(7/7 CAUGHT). This leg: clippy 0 and static 0 on the inherited head (foreground), the bound test reproduced.

## Next step
Wait for the answer to #13159 / the layout fix (trace-at-build). Then rerun the direct gate on the synced
head; land. Then P3: block-precise touched frontier, process-wide bound on kept large blocks (#13044).
## Not to redo
Heap design, tests, plants (7/7), base/head counts, the §9 layout and signature diff above.

## Leg 7 (HEAP-PARK-RELEASE-4)
- Owner ruling 12-16 on #13159/#13160: land with the bound moved by the measured jitter. Measured on c01068687's code
  (mei, shipped harness): dynamic true fast 48, release 45. DYN_TRUE_BOUND =48/45, recorded as D-X.1004.
- Jobs: heap-park-release-4-gate (affected --run + hot_text_products under NIJI_FULL_PROFILE),
  heap-park-release-4-plants (handoff/HEAP-PARK-RELEASE-2-plants.txt). heap-park-release-4-measure was the measurement.
- Next: land. Then P3 (block-precise touched frontier, process-wide bound on kept large blocks, #13044);
  LAYOUT-JITTER-PLAN brings the row back to 47/45.
- RED at handback-check on 8d933c8de (gate and plants green on c01068687): (1) branch conflicts with next in
  crates/core/tests/data/hot_text_bounds.tsv: git fetch origin; git merge origin/next; resolve keeping DYN_TRUE_BOUND
  =48/45 unless next moved it (then remeasure); (2) plan/07-decisions/x-implementation-decisions.md is train-generated:
  move the D-X.1004 row into its source (see the handback-check NOTE), revert the generated file. Then resync, rerun
  gate (affected --run + NIJI_FULL_PROFILE hot_text_products) and plants, handback-check.

## Leg 8 (HEAP-PARK-RELEASE-4, refresh 1)
- Merged origin/next 73f10066a (merge 6b0b4442f): hot_text_bounds.tsv taken from next (DYN_TRUE_BOUND =46/44), the
  generated x-implementation-decisions.md reverted to next. D-X.1004 DROPPED: coordinator note 18:47Z says this change moves
  no start-up count, do not change the bound. Measured on the merged head (mei, heap-park-release-4-measure2): dynamic true
  fast 46 of 46, release 43 of 44 (test says lower to 43: INFORMATIONAL, row left alone per the note); hot_text_products green both.
- Jobs started on mei: heap-park-release-4-gate2 (affected --run + NIJI_FULL_PROFILE hot_text_products, ~/work/HEAP-PARK-RELEASE-4/gate.sh),
  heap-park-release-4-plants2 (handoff/HEAP-PARK-RELEASE-2-plants.txt, dir /mnt/zram/claude/HEAP-PARK-RELEASE-4/plants-2),
  heap-park-release-4-gui (waits for gate2, then MEM-FOOTPRINT-PLAN gui.c `8 0` x3 via the role products (release) and x3 on glibc).
- Next: jobwait gate2 plants2 gui; read the gui pdirty_kB lines (coordinator note #13180: report gui shape and the burst shape
  on the final head; burst = .scratch/HEAP-PARK-RELEASE/gui.c `burst`, see its run.sh); write the report json (jobs gate2, plants2,
  measure2, gui), handback-check, hand back COMPLETE. superseded: heap-park-release-4-gate, -plants (pre-merge head).

## Leg 9 (HEAP-PARK-RELEASE-4, refresh 2)
- plants2: 7/7 CAUGHT (handoff/HEAP-PARK-RELEASE-4-plants.txt). gate2 rc 1: affected=1, full hot_text_products=0 (green). The one red:
  xtask modules::plants::tests::every_build_of_a_run_gets_one_build_tag panicked "copy 2 is free" (xtask/src/plants/tests.rs:254;
  take_warm(warm, 1) returned None). No xtask file differs from origin/next. Not classified: the repeat job heap-park-release-4-xtrepeat
  was refused by affected ("--only: no test target `xtask tests that run no products`"); find the target name with `affected --list`.
- Shape on the final head (mei, role products after gate2 = NIJI_FULL_PROFILE build, ld.so + libc.so.6):
  gui.c `8 0` threads exited pdirty_kB niji 6664 / 7368 / 8080, glibc 1268 / 1272 / 1268.
  burst (.scratch gui.c `burst`) after_exit niji 4592 / 3892 / 3900 kB, glibc 1260 / 1264 / 1268 kB.
  This DOES NOT MATCH leg 5 (head 592-768 kB, base ~950 kB on the pre-merge head). Unexplained; base on current next not measured.
- Next: (1) list affected targets, flake-check the xtask test with --repeat 10; (2) measure burst and gui `8 0` on the merge base
  73f10066a built on the same role (same harness) to learn whether the change still gains on current next; (3) gate, handback-check.

## Leg 10 (HEAP-PARK-RELEASE-4, refresh 3, last of the run): ended INCOMPLETE on context
- origin/next moved to 5ef914bd9 (review docs only; merges clean); not merged.
- xtask red, likely cause (not proven by a repeat): every_build_of_a_run_gets_one_build_tag runs in its own temp dir (pid-keyed), so
  plants2 sharing the role's warm pool is not it. take_warm(.., 1) returns None only when copy-2.lock is still flock-held. Likely an
  open-file-description race: another test thread's spawned child (between fork/clone and exec) still holds the lock fd after the
  run drops it. That is an xtask test defect, not this change (no xtask file differs from next). Flake check still not run:
  `--only` rejects both `xtask tests that run no products` and `xtask unit tests (cargo test -p xtask)`; find the exact name
  (affected --help/--list output format) before --repeat 10.
- Job heap-park-release-4-headshape (plain jobrun) never started (empty log); headshape2 (jobrun --script) ran, but
  shape.sh reached mei empty (ssh `< file </dev/null`: the last redirect wins), so it measured nothing. ~/work/HEAP-PARK-RELEASE-4/
  shape.sh must be copied again before use. The base worktree is at .scratch/HEAP-PARK-RELEASE-4/base (73f10066a).
- Next (in order): (1) copy shape.sh again; on the role synced from the base worktree (--base), run it as `baseline` with tag base; resync
  head, run it with tag head: this tells whether burst/gui still gain over next (leg 9: head 3.9-4.6 MB burst vs leg 5's 0.6-0.8 MB);
  (2) find the --only name, run --repeat 10 on the xtask test; (3) gate3 (gate.sh) on the synced final head, handback-check.

## Leg 11 (HEAP-PARK-RELEASE-5): base against head, one harness, one host
- Merged origin/next 5ef914bd9 (docs only). clippy and static clean on the merged head (shiki:~/w/sh4).
- Harness checked in: `handoff/HEAP-PARK-RELEASE/shape.sh` (`build <tag>`, `measure [n]`, `head [n]`) with
  `handoff/HEAP-PARK-RELEASE/threads.c` (burst shape) and `handoff/MEM-FOOTPRINT-PLAN/gui.c` (`8 0`). Both trees were built with
  default-profile `cargo xtask so` on the same role. Each round runs base, head and glibc back to back. THP `madvise`.
  Jobs: heap-park-release-5-shapebase (base = origin/next 5ef914bd9), heap-park-release-5-shape (head e5c8f5639 + measure).
- Medians of 5, kB Private_Dirty (shiki, Haswell, 26 CPUs):

  | shape | base (next) | head | glibc |
  |---|---|---|---|
  | gui `8 0`, after the threads exit | 26180 | 7704 (6384-8484) | 1272 |
  | burst, after exit | 16520 | 6688 (6608-7384) | 1268 |
  | burst, after exit - before threads | 16360 | 5320 (5308-6016) | 1156 |

  Head is clearly below base on both shapes (-71% gui, -67% burst delta). Base is steady to +-10 kB; head varies from run to run
  (which parked cache a later thread adopts depends on how the threads interleave).
- Explaining the earlier numbers. Leg 5's "head 592-768 kB, base ~950 kB" were burst *deltas* measured on mei against a "base" that was
  the branch with only the park-time `retire_all` line removed (.scratch run.sh), not next, so they cannot be compared with next. Leg 9's
  3.9-4.6 MB was the *absolute* after_exit. Run alone (no job running), the head reproduces it here: after_exit 3900/4596, before 144/148.
  Inside the measure job (gate build running at the same time), head before_threads read 1296-1368 vs base 140-160. A process start is
  the same in both (gui `start` 144/148 kB), so the extra 1.2 MB seen in the job is not explained yet: the before value is taken before any
  thread exists. Whether the merge with next (P1) lost part of leg 5's gain was NOT measured. To find out, build pre-merge code 6cc2363dc
  as tag `pre` and measure base/head/pre with no other load.
- xtask red (every_build_of_a_run_gets_one_build_tag): rerun once inside heap-park-release-5-gate (selected as `xtask unit tests
  (cargo test -p xtask)`): passed (gate log: "ok xtask unit tests on the fresh products"); did not repeat. A separate story owns the fix.
- Plants: heap-park-release-5-plants 7/7 CAUGHT (handoff/HEAP-PARK-RELEASE-5-plants.txt).
- heap-park-release-5-gate (affected --run, direct) green on e5c8f5639. Next: land (the gain over next is measured). Follow-ups for P3: the run-to-run spread of head and the 1.2 MB in
  `before` under load; the gap to glibc (head 5.3 MB vs glibc 1.2 MB for 8 exited threads).
