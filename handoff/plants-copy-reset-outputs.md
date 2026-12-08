# PLANTS-COPY-RESET-OUTPUTS: handoff (shift 2 -> shift 3)

Branch task/plants-copy-reset-outputs. Role keke:~/w/r1, synced at code commit 432aa39ce (same code as the head;
later commits are prose only: plants file, this note). Brief: a plant never sees files an earlier plant's command
wrote (team finding #29). Read the brief's Proof list.

## Done (do not redo)
- xtask/src/plants/reset.rs (module doc = design), wired into run_copy (plants.rs): `reset::tree(src)` before the copy
  (stat of every source-area tree path: a tree file whose stat later differs "changed after the run started" and is
  refused), `ready` mark after the copy check, snapshot before the mutant, reset after the restore, one line per plant
  `copy reset to its pre-plant state (recorded N paths, M hard links, in Xs; reset in Ys: ...)`; products state set
  back when nothing was lost, else products_hold_mutant = true. sync_warm removes a left target/.plants-pre-plant.
- Why tree stats, not a `start` clock mark (shift 2 finding): toy trees written in the same coarse tick as the mark
  were refused (3 unit tests red). The ready mark stays (its tick only over-stashes).
- Tests: records moved outside the copy (`record()` helper; per-copy `../builds-<copy>.txt`); products test runs two
  variants (cp in place -> lost -> so-restore before u2, 3 builds; rename -> put back, 2 builds); new
  `a_plant_never_sees_files_an_earlier_plants_command_wrote` (cold + warm) and reset.rs
  `a_reset_undoes_every_kind_of_change`. keke job plants-copy-reset-outputs-t3: 50/50 plants:: tests ok.
- XTASK_AUDITS row for plants/reset.rs; docs/plants.md step 4 paragraph; records/decisions/D-X/D-X.200.toml.
- Proof BEFORE (origin/next code, keke): plants-copy-reset-outputs-before2: shared A CAUGHT, B1 CAUGHT "declared
  equivalent, but caught" (log: PLANTED_A x831), D CAUGHT by timeout, B2 CAUGHT (A's leftover masks D's); alone B1/B2
  EQUIVALENT. plants-copy-reset-outputs-before-killed (proof-killed.plants: D, B2; --timeout 90): B2 CAUGHT, its log
  PLANTED_D x831. (First label ...-before was void: baseline timed out at --timeout 120 while building xtask.)
- Scratch (keke ~/work/PLANTS-COPY-RESET-OUTPUTS, copies on chisato scratch): proof.sh <tag> [files] (files: shared
  alone killed), proof-29.plants, proof-29-alone.plants, proof-killed.plants, t.sh (plants:: unit tests).

## Running at handover
- keke plants-copy-reset-outputs-after (proof.sh after: shared, alone, killed on head code). Expect all B
  EQUIVALENT; the reset lines give the per-plant reset seconds. Read with
  grep -E "^proof|: (CAUGHT|EQUIVALENT|SURVIVED|WARN)|copy reset" ~/logs/plants-copy-reset-outputs-after.log
- keke plants-copy-reset-outputs-gate (cargo xtask affected --run, queued 07:57Z).

## Exact next steps
1. jobwait after + gate. Fix anything red (then resync, new labels -gate2 ...).
2. Sync the role (prose commits: plants file), then plants job on
   handoff/PLANTS-COPY-RESET-OUTPUTS-plants.txt (9 plants, cmd `cargo test -p xtask --bins -- plants::`), label
   plants-copy-reset-outputs-plants, --dir /dev/shm/claude/PLANTS-COPY-RESET-OUTPUTS/plants-1 --timeout 600; commit
   results.txt over the plants file.
3. Timing (brief: per-plant time before/after on a real plants file): handoff/AFFECTED-PACKAGING-LD-plants.txt
   (9 xtask plants) in role r1: after (head) then before (sync a worktree at origin/next into r1, run, re-sync the
   branch). Run each twice if the warm copy is cold; compare per-plant time from log mtimes + reset line seconds.
   Do this when no gate/plants job of mine runs in r1. Put the numbers into D-X.200 (cost per plant) and the report.
4. precheck job on the final synced head (`cargo xtask precheck --jobs <labels> --head <sha>`), report json
   (handoff/reports/PLANTS-COPY-RESET-OUTPUTS.json), handback-check, hand-back with JOBS line (before2,
   before-killed, after, t3, gate, plants, timing labels, precheck).
