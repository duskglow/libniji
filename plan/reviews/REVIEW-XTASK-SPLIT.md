# REVIEW-XTASK-SPLIT: is chain XTASK-SPLIT a rabbit hole?

Independent review, 2026-12-11 (written about 15:10Z to 15:30Z), triggered by the rabbit-hole tripwire (5 stories). Evidence: the ops
run records, each member's story log, brief and hand-off report, the code reviews CR-XTASK-SPLIT-2-R1,
CR-XTASK-SPLIT-3-R2 and CR-XTASK-SPLIT-4-R3, and git on origin/next c2f4fa143 and origin/task/xtask-split-5 a90a19fef.

**Verdict.** The work is not a rabbit hole. The landing process is: it does not converge. The split was done in leg 1
(04:26Z) and judged sound by the first code review (09:12Z: "The split itself is sound"). It had a green gate and green
plants on four heads. About half the spend since then has gone into re-merging `next`, which edits the five files being
split about 11-15 times a day, and into fixing defects that the hand merges introduced. This is a move of hot files with
no freeze, and it loops on its own: the longer the branch lives, the more hunks there are to port, the more porting
defects appear, and the more review rounds follow. The owner's hold (14:49Z) breaks the loop for this chain, though it had
already leaked once (below). **Recommendation: continue, with named changes** (last section).

## What the chain is

Five members, one branch line: task/xtask-split, then -2, -3, -4 and -5. The goal is to split xtask's five largest
files (affected, so, plants, bench, headers) into modules without changing behaviour. The premise is CODE-HEALTH-BASELINE
(xtask is the worst area by every size signal).

| member | wall time (Z) | cost | calls | what it did | how it ended |
|---|---|---|---|---|---|
| XTASK-SPLIT (2 legs) | 01:36-05:05 | $7.57 | 203 | split (leg 1); fixed affected's reader scan so selection is unchanged (leg 2) | red: verify, plants job rc 1 |
| XTASK-SPLIT-2 (2 legs) | 05:51-09:02 | $5.82 | 178 | plants fix; split test modules select as xtask tests; merged next twice (15 hunks) | red: R1, 1 blocking (stale pointers) |
| XTASK-SPLIT-3 | 09:18-10:32 | $2.36 | 58 | pointer sweep (46 files) | R2 found 2 more pointers; the coordinator fixed them and approved (10:40); red: CI CONFLICT 11:19 (5 files) |
| XTASK-SPLIT-4 | 11:23-14:20 | $3.33 | 110 | merged next 3 times (63 hunks) | red: R3, 2 blocking, **both introduced by the merges** |
| XTASK-SPLIT-5 | 14:54-live | - | - | 6th merge, the two R3 fixes | head a90a19fef **already conflicts again** (so.rs) |

Total for the four ended runs: $19.09 and 10.8 agent-hours, plus the live run. That is 13.7 h of wall time since the first admission.

## Premise check (the tripwire's numbers)

- **Cost, runs, continuations, reds: correct.** $7.57 + $5.82 + $2.36 + $3.33 = $19.09, the same as the trigger. There were
  4 red events; the trigger counts 3 because CI CONFLICT is excluded on purpose (`NOT_FAILURE_REDS`).
- **"No measured gain in runs.impact": true by the tool's rule, but misleading.** Every member's report carries
  measured gains: xtask files over 2,000 code lines 4 -> 0 (measure.py), files over the huge-file limit 2 -> 0 (`cargo xtask
  health`), and lines over 120 characters 4,114 -> 3,492. The tripwire skips the impact of superseded members ("its branch
  never lands"). In a continuation chain, every member but the live one is superseded, so the gain shows only once the
  last member hands back. The gain is **measured and unlanded**, not absent. It is also a **proxy**: file size within one
  namespace, since the parts are glob-imported (R1 note: "parts are glob-import files, not boundaries"). What the proxy
  stands for, cheaper reading of xtask by agents and fewer conflicts, is unmeasured.

## Cost vs gain

The split per activity, **estimated** from the legs' outcomes (no per-activity accounting exists):

- The split and its necessary follow-ups (the split, the selection fix, the pointer sweep): about $9.9. Any plan pays this.
  The pointer sweep belonged in leg 1's scope.
- Merge churn (XTASK-SPLIT-2 leg 2 $2.05, XTASK-SPLIT-4 $3.33, part of XTASK-SPLIT-2 leg 1, most of XTASK-SPLIT-5): about
  $5.4-9.2, **30-50% of the chain, and the share is rising**.
- Gain: measured (size signals above), not landed, and realised value 0 so far. Stopping now would discard about $10 of
  finished and reviewed work to save one more merge.

Measured on next, by first-parent commits touching the five files: 12 (12-08), 5 (12-09), 15 (12-10) and 11 (12-11, to
15:05Z). That is about 20% of all landings: affected.rs 20 commits in 7 days, so.rs 15, plants.rs 12, bench.rs 4, headers.rs 3.
A branch that stays unlanded for 13 h meets about 6 conflicting landings, which matches the 6 merges done. Forward cost
when it lands: 3 live unlanded branches edit a split file (PRODUCTS-AREA-BINARIES-5, EBC-ONE-ENGINE-LINT,
CODE-HEALTH-RATCHET-3, all in affected.rs), out of 38 unlanded task branches from the last 24 h. That is small.

## Premises that look false

1. **"next should not move under your files again"** (coordinator note, XTASK-SPLIT-5 brief, 14:49Z). False 16 min later.
   STATIC-ARCHIVE-NODEBUG-2 was already inside a train (merged 14:31:45Z as 283946101, +66 lines in xtask/src/so.rs). It was
   held at 14:49:42Z and landed anyway at 15:04:55Z (next c2f4fa143). XTASK-SPLIT-5 had merged the older next at 14:56Z;
   `git merge-tree a90a19fef c2f4fa143` gives CONFLICT (content) in xtask/src/so.rs. I flagged this as #11048 at about
   15:08Z, and the coordinator told XTASK-SPLIT-5 to merge once more.
2. **"The shared cause is being fixed structurally (XTASK-SPLIT lands first ...; a self-registering check list is owed after
   it)"** (XTASK-SPLIT-5 brief, "Why it keeps going red"). Most of the xtask merge churn on 12-11 is not the split's. In
   24 h, 9 CI CONFLICT reds: 7 on xtask/src, **5 on xtask/src/main.rs** (SAFE-STATIC-CHECK, CODE-HEALTH-RATCHET,
   EBC-MODE-TYPES-4, TEST-TIME-BOUNDS-2, EBC-DERIVE-ONCE-4), and 1 for the split itself. The split does not touch
   main.rs (`git diff <merge-base> task/xtask-split-5 -- xtask/src/main.rs` is empty). So the interim fix (owe #509) has
   no technical dependency on the split, yet it waits on `landed:XTASK-SPLIT-4`. The registry (#491) may touch check
   modules inside the split parts, so it can reasonably wait. Note for #509: `static_list()` returns
   `[(&str, StaticCheck); 51]` with all 51 entries on one line of 1,994 characters. One entry per line is not enough,
   because the `; 51` count line would still conflict on every addition: drop the fixed length (a slice) as well.
3. **"ongoing, not a stop-the-world rewrite"** (owner 12-10/12-11, quoted in the original brief's premise). A one-story
   move of five files that take 20% of next's landings is in effect stop-the-world for those files. Under the brief as
   written (size M, no freeze, no landing plan), it could only land under a freeze, and that freeze came at member 5. The
   owner's frame (incremental) was right. The brief's scope (all five files at once) did not follow it.

## Processes due for a rethink

1. **Hand-ported merges of moved code (systemic, recurring).** The six merges each used a scratch "porter" (place a
   hunk where its old lines match), rebuilt for every run and never kept. R3 traced both blocking defects to it: next's
   new libc.so.6 relink block landed in the interpreter's part through context matching, and a record resolution
   reverted an earlier fix. This is the same pattern R1 and R2 found (a stale pointer in each round). Moves are a theme,
   not a one-off: PRODUCTS-AREA-BINARIES (5 runs, $34.85, merged with next under ruling #10350), CODE-HEALTH-RATCHET-2
   ("merged origin/next three times"), and STATIC-ARCHIVE-SPLIT, now stacked on XTASK-SPLIT-5. Fix at the cause (principle
   5):
   (a) **a file freeze from the moment a move story is approved**, covering stories already in a running train;
   (b) **move by recipe**: a committed manifest (item -> part) and an xtask command that applies it to any base. A conflict
   is then fixed by re-running the recipe on the new next, not by porting hunks. An item next added that the manifest
   does not name stays in the parent and is reported, never placed by context. Either (a) alone, or one file per story,
   would have bounded this chain. (b) makes later splits cheap.
2. **A hold does not stop a story that is already in a running train** (STATIC-ARCHIVE-NODEBUG-2, above). The hold tool
   should say so when the hold is set ("in train N; it will land at its end"), so that a freeze is not believed tighter than
   it is. The coordinator has this listed (#11048 answer).
3. **The continuation drafter stacks "(to recheck on current next)" once per continuation.** The XTASK-SPLIT-5 premise
   line carries it 4 times after every number ("41,744 lines (to recheck on current next) (to recheck ...) ..."), which
   makes the premise unreadable (E6, E7). It should be idempotent: skip a number that is already marked.
4. **The hand-back check counts moved test lines as added** ("tests: +6789/-0" on XTASK-SPLIT, up to +6934 on -4; an alert
   on -2, where the agent had to prove the lines were moved). Move detection (git's `--color-moved` or a normalised
   line-multiset comparison, which R3 already did by hand) would stop the false alarm for every future split.
5. **The tripwire's gain rule for continuation chains** (Premise check, above): report "measured, unlanded" gains from
   superseded members as their own class, so the premise of a review like this one is accurate.

## Recommendation

**Continue, with named changes.** The remaining cost is one merge and two small fixes. The alternative discards about $10 of
approved work and the measured size gain.

- Land XTASK-SPLIT-5 under the hold. Make the hold cover any train in progress: check a train's contents before trusting
  that next is still. Do not open another review round for a merge-only delta. The cap is reached, and the coordinator's
  check of the ported hunks (R3's line-multiset method) is enough.
- Stop rule: if XTASK-SPLIT-5 goes red again for a merge reason, do not draft XTASK-SPLIT-6. The coordinator freezes the
  five files, merges the hold queue first, and the split is redone or rebased once on the frozen next.
- Before STATIC-ARCHIVE-SPLIT or any other split of a hot file: put the freeze from approval and the pointer sweep in the
  brief's scope. Consider move by recipe (RULING NEEDED in the hand-back).
- Brief owe #509 (static_list one entry per line plus a slice, no fixed length) without waiting for the split. Five of
  the nine CI conflicts in 24 h were on that line.
- Value of the split itself: after landing, measure what the proxy stands for: CI conflicts on xtask files per week, and
  tokens per xtask story, before and after. Then decide whether more code-health splits are worth their landing cost.
