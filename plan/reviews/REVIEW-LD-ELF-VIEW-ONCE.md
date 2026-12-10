# REVIEW-LD-ELF-VIEW-ONCE: independent review of chain LD-ELF-VIEW-ONCE

Reviewer run, 2026-12-10. Trigger: the rabbit-hole tripwire ($21.71 >= $20 with no landed measured gain).
Members: LD-ELF-VIEW-ONCE (run 1, three legs), LD-ELF-VIEW-ONCE-2 (run 1, two legs).

**Verdict: not a rabbit hole. Land LD-ELF-VIEW-ONCE-2 as it stands. Spend no more agent runs on the chain.** The
gain is large, measured twice (by the agent and, separately, by the coordinator per branch). Nothing more needs
doing in the story. It is waiting for a CI train.

## State at review time

- LD-ELF-VIEW-ONCE: red (an INCOMPLETE hand-back, by design), held: it closes when -2 lands.
- LD-ELF-VIEW-ONCE-2: `queued_ci` since 12-10T13:14Z (manual finish, owe #376, owner-approved). No agent run since
  12-09T21:22Z. The branch merges cleanly into next 0f20730ba (`git merge-tree`), and the DYN_START_RATIO rows on
  next are still the ones the branch lowers from.
- The tripwire fired at 12-10T15:53Z. That is 18.5 h after the chain's last agent work and 2.6 h after -2 joined
  the CI queue.

## Premises that look false

1. **"14 measured gains"** (brief, from runs.impact) counts the same effects twice. Run 1 reported 5 perf gains on
   the loader-object-record-3 base. Run 1's branch never lands. Run 2 measured the same effects again after the
   restack, on a different base, and reported 9 gains (6 perf, 2 faults, 1 size). So 5 + 9 = 14. The tripwire
   counts a carried-forward entry once only when its key (kind, what, before, after) matches. A re-measurement on a
   new base never matches. The gains that will land are -2's 9 rows: about 6 distinct effects (phase P, bare start,
   ls, vim, python3, dlopen) plus faults and arena size.
2. **"1 failure red"** is not a failure of the change.
   - The red counted is run 1's verify red. The run handed back INCOMPLETE and said "do not land yet". Its gate-2
     failed `init_dynamic_empty_main_stays_within_its_instruction_bound` only on the ratchet's **tighten** side:
     "ratio 16144/10000, more than 10% under 18070/10000: tighten its DYN_START_RATIO row". The gain was bigger
     than the bound's window.
   - The other red, -2's CI red in train 1167, was STATIC-MALLOC-INTERNAL-3's +2,396 instructions on top of -2's
     tightened bound (coordinator note #9956, per branch). It was finished as explained, so the tripwire already
     ignores it.
   - Reds that this chain's code caused: 0.
3. **"Cost growing"** (E4: "a chain whose cost grows without measured gain"). The cost stopped growing at
   12-09T21:22Z. The tripwire fired because TRIPWIRE-HONEST-GAINS (deployed 12-10T03:47Z) counts only LANDED gains,
   and the landing is waiting for CI. The rule (owner ruling #8157: $20 with no landed gain) was applied as
   written. But at the time it fired, the chain was waiting in a queue and nobody was still working on it.

## Cost vs gain

Cost: 2 runs, 5 legs, 1 continuation, 1 budget extension, 6.6 agent-hours, $21.71.

Gain: **measured**, in the agent's numbers below and in the coordinator's separate per-branch count:

| Row (Zen 1, -2's base vs head) | Before | After | Change |
|---|---|---|---|
| Phase P (ELF view parse and checks), bare dynamic start, single-step trace | 27,304 | 12,894 | -52.8% |
| Bare dynamic start, user instructions (perf stat -r 30) | 421,843 | 404,702 | -4.1% |
| `ls --version`, user instructions | 857,520 | 814,875 | -5.0% |
| `vim --version`, user instructions | 7,908,110 | 7,754,026 | -1.9% |
| `python3 -I -S -c pass`, user instructions | 26,136,662 | 26,072,209 | -0.25% |
| dlopen of 52 libraries, user instructions | 15,565,460 | 14,857,882 | -4.5% |
| `ls --version` page faults | 203 | 200 | -3 |
| Start scratch arena | 4,384 B | 4,144 B | -240 B |

- **Separate check (coordinator, #9956, Zen 1).** On the test's dynamic-empty-main count, next measures 147,965
  and next plus -2 measures 132,378. That is -15,587 instructions (-10.5%). The ratio to the host C library drops
  from 1.544 to 1.381. This is P2's headline start-up indicator. For an M-size story, that is one of the largest
  single steps toward parity this week.
- **Coverage added.** An object with ten PT_LOADs. A start-time dependency whose string table sits in a writable
  segment. A duplicate DT_GNU_HASH is refused.
- **Was the continuation needed?** Yes. Run 1 left +1 page fault on two start rows, which breaks the ratchet
  ("no start row slower in faults"). Run 2 traced the fault: reloc::Obj grew 16 B, which pushed the third start
  record into the arena's second page. Run 2 removed it by dropping Obj's duplicate Elf copy. Run 2's second leg
  turned a surviving plant into a caught one by adding a real test.
- **Avoidable spend, small.**
  - Run 1's first gate went red because the agent's own product build ran in the same role directory (#9841).
  - One hand-back check went red on a job label that never existed (`plants-3`).
  - Two of run 1's three legs were refreshes that mostly waited on trace jobs.
  - Together these are perhaps one leg of the five.

## Processes due for a rethink

1. **The tripwire fires on chains that are only waiting for CI** (E3, E8). When every open member is `queued_ci`,
   `finished` or held, and no run is live or ready, the chain's cost cannot grow. A review then looks at finished
   work. Recommendation: defer the alert while the chain is in that state. Fire if a member goes red again or a new
   run is admitted. If it lands, the landed gain re-arms the chain anyway. This changes how owner ruling #8157 is
   applied, so it is a ruling (below).
2. **Gain counting across continuations** (E4 accuracy). Count gains only from the latest report of each chain
   member that will land. Or treat an entry with the same kind and `what` on a superseded member as carried
   forward. With today's key, every restack doubles a chain's gain count, and that makes the digest's frame check
   less trustworthy. This is a tooling fix for the coordinator.
3. **A gate red on the ratchet's tighten side counts as a failure red.** "More than 10% under: tighten" means the
   change exceeded its bound's window. It is the gain showing up, not a defect. The tripwire's red count could
   leave it out, as it already does for INCOMPLETE hand-backs.
4. **Attribution of start-up bound reds** (already owed: #341, due by 12-15). A story that legitimately tightens
   `hot_text_bounds.tsv` then gets blamed, by file overlap, for any other story's start-up growth in the same
   train. That happened to -2 in train 1167. The SYSTEMIC alert of 12-10T13:25Z (4 stories red on this one test in 3
   days) is largely this one pattern. The ratchet itself worked: the +2,396 was real growth from another story.
   Per-branch counting in CI attribution would have saved the manual finish and this chain's hold.

## Risk at landing (for the coordinator, not a blocker)

- **Headroom.** -2 lowers every DYN_START_RATIO row by the Zen 1 gain. Only the Zen 1 fast column was measured by
  the test itself: 13,911 against 13,969, about 0.4% headroom. The coordinator's Zen 1 count gives about 1.1%.
- **On the CI gate host (Skylake-SP).** Train 1167 counted 134,868 against the host C library's 101,501, ratio
  13,288 against the new bound 13,182, with STATIC-MALLOC-INTERNAL-3 in the train. Subtracting that story's Zen 1
  +2,396 gives about 13,051. That is about 1% under the bound. This is an estimate: the delta comes from another
  CPU class.
- **What could still turn it red.** Any library story in the same train that adds about 1% to dynamic start-up,
  or start-up growth that landed on next since 12-10T01:57Z. Neither is known to exist.
- **Decision rule.** If the train with -2 goes red only on this test, count next against -2's head per branch. If
  next alone is over -2's bound, next grew. If only -2 is over it, re-tighten from a measured count in an S-size
  fix-and-land continuation. Do not reopen the design.

## Recommendation

**Continue with a named change:** no more design or performance work on this chain.

1. Let LD-ELF-VIEW-ONCE-2 go through CI as it stands. If possible, put it in a train with no other story that
   changes start-up library code (rule above).
2. On landing, close the chain. Pay owe #355: a snapshot, and tell Yohane the start-up numbers.
3. Leftovers (the last ~3% of phase P, the dlsym probes' +0.2 fault noise) wait for the loader design series, as
   ruling #9839 said. They do not justify a new story.
4. Ops changes 1-3 above, for the coordinator. Item 1 needs the owner's yes.
