# REVIEW-STRING-KERNELS-ZEN1-MID: independent review of chain STRING-KERNELS-ZEN1-MID

Reviewer run 2026-12-09, triggered by the rabbit-hole tripwire (3 reds >= 3). No code changes.
Members: STRING-KERNELS-ZEN1-MID (leg 1), -2, -3 (run), -4 (ready, not admitted at review time).

## Verdict

**Not a rabbit hole in the work; a rabbit hole in the landing.** Every leg delivered measured gains, with green
tests and plants. All three reds came from hand-back mechanics, not from code. In 12 h nothing landed because each
mechanics red was answered by a full-size continuation that also carried the scope forward. Recommendation:
**continue with a named change.** Narrow -4 to "land `a5a092a8e`" and stop the kernel work in this chain. Park the
remaining rows behind the owner's 05:51Z ruling ("residual gaps to parity wait until the design series is in, then a
full measurement decides what is left"), or brief them as one fresh story off `next`.

## Premise check (the tripwire's numbers)

| Claim | Check | Result |
|---|---|---|
| 3 runs, 10.6 agent-h | admitted to hand-back: 03:47-07:15, 08:12-11:38, 12:04-15:43 | 3.47 + 3.44 + 3.66 = 10.57 h: true |
| 3 reds, not INCOMPLETE | leg 1 PENDING JOBS, legs 2-3 COMPLETE, all red by handback-check | true |
| 14 measured gains | the three reports hold 16 impact entries; 2 coverage entries have null before/after | 14 numeric: true |
| "largest: coverage 512 -> 768 bytes" | ranked by raw delta across units | misleading: the largest real gains are memchr_128 93 -> 62 and strlen_128 65 -> 44 instr/call (-33 %, -32 %) |

The numbers are right. The reading they invite ("cost growing, gain small") is not. Every red is procedural (below).

## What each red really was

| Leg | Red head (from the report json) | Branch tip at hand-back | Red reason | Was the code at fault? |
|---|---|---|---|---|
| 1 | `0b7820973` | `22bb5fd62` (07:06:31, before the 07:15 hand-back) | job `percall-after-2` "tested other content" | No. The tip names `percall-after-3`. The 07:06 verdict on the json head was reused at 07:16. |
| 2 | `86d21fa22` | `86d21fa22` | gate-3 still running; role held `5853c26a7` | No. `5853c26a7..86d21fa22` = handoff + report only. gate-3 then ended rc=0 (11:39). Should have been a PENDING JOBS hand-back. |
| 3 | `202be2235` | `a5a092a8e` (15:24:49, 19 min before the hand-back) | train-owned `plan/07-decisions/s04-...md` changed | No. The tip had already restored it and written `records/decisions/D-4/D-4.72.toml`. The tip diff vs `next` touches nothing in `plan/07-decisions/`. |

The code evidence: `-2-gate-3` rc=0 (direct tier, covers the leg 1 and 2 code), `-3-gate` rc=0, and plants at 12/12,
8/8 and 5/5 CAUGHT. `a5a092a8e` merges into today's `next` with no conflict (`git merge-tree`, rc 0). Since the merge-base
(185 commits behind), `next` changed one of the chain's ten code and record files (`crates/boundary/src/ffi.rs`,
merged cleanly) and none of its kernels (`scan.S`, `fold.S`).

## Premises that look false

1. **"The family was tuned on Intel hosts and the Zen 1 path does more vector steps"** (leg 1 brief, "The change").
   Leg 1 found that libniji runs one AVX2 path, with identical counts on Zen 1 and Skylake-SP. The gap is AVX2
   path structure, not Zen tuning. The ratios differ by host only because the reference picks different variants
   per CPU. So the gains apply to every AVX2 host, the "Zen 1" framing is the reference's per-host choice, and the
   libniji side of a count can be taken on any AVX2 build host. Exception: the copy entry's `rep movsb` window
   differs by host (Skylake-SP from 4096 B).
2. **"Done: each listed row at most 1.05x stock"** (leg 1 brief) did not survive leg 3's profile.
   memcpy/memmove_1024 is at 155 vs 135 (1.15x). The only known remaining idea saves about 3 (to about 1.13x), and the
   larger one (a held 128-byte head) was already rejected by timing. For this row the target needs a design, not a
   further leg.
3. **Chain scope vs the owner's 05:51Z ruling.** The chain was briefed at 03:17Z from PARITY-SWEEP-1209 section 4.
   At 05:51Z the owner ruled "residual gaps to parity wait until the design series is in, then a full measurement
   decides what is left". The continuations at 07:46Z, 11:45Z and 15:50Z still carried the full parity scope ("do the
   next steps"). Whether that ruling covers these rows is the owner's call (RULING NEEDED below). As written, it
   reads as covering them.

## Processes due for a rethink

1. **The report json's `head` overrides the hand-back's `branch: ... head:` line** (liella-ops `ops/dispatcher.py`
   line 694, `hb.head = data.get("head") or hb.head`). A committed report can never name its own commit, so the
   json head is behind the tip by construction. Legs 1 and 3 were judged on exactly their json heads, while the fixes
   were already on the tips. Combined with the per-head verdict cache (`hb_lookup`), leg 1 got a 10-minute-old red
   re-applied. Fix: the message's branch/head line wins, or the pushed branch tip is read, with the json head as a
   fallback only. This is the same class of bug as the 12-03 note in the same file, so it has recurred.
2. **The precheck's head check is sha-exact; its jobs check is not.** The jobs check already accepts drift that is
   "only in prose (handoff/, docs/, records/, results/, *.md)". The head check is RED for the same drift. In all three
   legs, the true tip's precheck was red only on `head` (role at `e506b6204` / `5853c26a7` / `22fdac488`), and the
   unsynced commits were handoff, report and records only. The report commit is by design the last commit of every
   run, so every hand-back needs one more sync and precheck after it. Leg 1's log shows the chase: two commits just to
   name the final-head jobs. On leg 3's tip the train-owned check also judged the role's stale tree: it flagged an
   edit the named head had already reverted. Fix: give the head check the same prose tolerance, and have checks named
   for a head read that head, not the role tree.
3. **A continuation after a mechanics red is a full M-size "do the next steps" brief** (160 calls each). The red
   needed one sync and a precheck. Each continuation instead opened the next kernel, so the branch kept moving, a new
   report commit was needed, and the cycle repeated. Results: 0 landed in 12 h, a dependent story
   (STRCPY-MEMCMP-SHORT-CLASSES) stacked on it the whole time, and a stack drifting from `next`. Fix: when every red
   reason is a mechanics reason (head/sync, job staleness, train-owned file, report shape), the continuation is S-size
   "fix and land", with scope frozen. Further work is a new story from `next` after landing.
4. **A PENDING JOBS hand-back that goes red for another reason loses its pending jobs.** Leg 1's final named gate
   (`string-kernels-zen1-mid-gate-4`) ended rc=1 at 08:48: all suites passed and only `cargo xtask static` failed.
   That was an hour after -2 was briefed (07:46), and no record mentions it. Later gates (`-2-gate-3`, `-3-gate`, rc=0)
   cover the same code, so it is resolved in effect. The cause of that static red is unexplained (it may be the
   LAYOUT contract row fixed in `e506b6204`, if gate-4 ran on older content; not verified). Fix: the dispatcher
   records the end of every named job of a red story and passes it to the continuation.
5. **Gate cost (E1, informational).** A `scan.S` change selects the products and native passes of every crate,
   including niji-math. `-gate-4` ran 3446 s. That is consistent with the open story-gate trend alert (+113 %); not
   analysed here.
6. **Frame-check ranking.** The digest and tripwire headline "largest gain" ranks by raw delta across units. That
   put a 512 -> 768 byte coverage sweep above a 33 % instruction cut. Rank perf gains by relative change, and list
   coverage separately.

## Cost vs gain

Cost: 3 runs, 10.6 agent-h, 3 reds (all mechanics), 2 budget extensions (160 -> 240 calls), 3 continuations
including -4.

Gain: **measured** (deterministic instr/call, libniji dynamic, Zen 1 build host; the count jobs ended rc 0), **none
delivered** (not landed):

| Row | Before | After | Reference | Leg |
|---|---|---|---|---|
| strlen_128 | 65 | 44 | 1.00x | 1 |
| rawmemchr_128 | 61 | 45 | 1.00x | 1 |
| rawmemchr_256 / strlen_256 | 76 / 74 | 67 / 72 | | 1 |
| memchr_128 / _256 / _1024 | 93 / 95 / 155 | 62 / 83 / 150 | 1.00x / 1.01x | 2 |
| memset_1024 / _16384 | 103 / 943 | 96 / 816 | 96 vs 82 (1.17x) | 2 |
| memcpy/memmove_1024 | 170 | 155 | 1.15x | 3 |
| memcpy_4096, 16 KiB, 64 KiB, 10k getline | | each -15 | 4096 now ahead | 3 |

Against the brief's done list:

| Row group | Status |
|---|---|
| strlen, memchr, rawmemchr | 3 of 7 row groups met |
| memcpy/memmove_1024, memset 129-1280 | 2 partly met |
| strcmp_eq_16..65, memcmp_eq_32 | 2 untouched |
| Zen 1 instr_limits rows | not done (cbench_memref has no 128-byte rows) |

Slower rows: 0 of 129 at the AVX2 level and 0 at the SSE2 level.

Gain per leg is falling:

| Leg | Row size | Instr/call saved |
|---|---|---|
| 1 | 128-byte rows | -16 to -21 |
| 2 | memchr | -31 |
| 3 | copies | -15 |

Leg 3's handoff lists the next items as about 3 (memcpy_1024 bottom-tested loop), 2-4 (memset entry word), a
ruling-gated +2/-7 trade (memset 129-256), and two untouched classes. This is the point where, by the owner's 05:51Z
ruling, the full measurement after the design series should decide.

## Recommendation

1. **-4: land, do not extend.** Sync `a5a092a8e` to the role and run precheck. Re-run only the jobs whose tested
   content differs in code (none: the post-job commits are prose and records). Hand back. No new kernel work in this
   chain.
2. Then STRCPY-MEMCMP-SHORT-CLASSES re-bases on `next`. It touches the memcmp head path. Fold memcmp_eq_31/32 in only
   if the owner wants residual rows now.
3. Remaining rows (memcpy_1024, memset_1024, memset 129-256, memcmp_eq_31/32, strcmp_eq_16..65, Zen 1 instr_limits
   rows plus the missing cbench_memref 128-byte rows): wait for the full measurement per the 05:51Z ruling, or one
   fresh story off `next`. memcpy_1024's 1.05x target needs a design note first, not a leg.
4. Tooling: rethink items 1-4 above. Items 1 and 2 caused all three reds in this chain, and the digest shows the same
   "sync final head, then precheck" step in other chains' refresh notes.
