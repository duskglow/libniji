# REVIEW-EBC-MODE-TYPES: is chain EBC-MODE-TYPES a rabbit hole?

Independent review (rabbit-hole tripwire, 2026-12-11T11:22Z). No code changes. Read: GOALS.md, the LOG tail,
`ops status`/`owes`/`digest`, `ops log` of all five members, their briefs, the three code reviews, the branch
reports and handoffs, read-only `runs`/`stories` rows, and the tripwire and code-review sources in liella-ops
(`ops/tripwire.py`, `ops/code_review.py`). Nothing was re-measured: this review needed no job.

**Verdict: not a rabbit hole. Continue with named changes.** The chain converged: round-3 code review APPROVE,
queued for CI. The only open item is a merge conflict with next that other stories caused. The gain is real and
measured. The tripwire did not see it because of two accounting defects. A structural review gap and a
continuation-template contradiction matter more than the chain's cost.

## 1. Premises that look false

**1a. "No measured gain recorded in runs.impact."** False. Run 2823 (EBC-MODE-TYPES, leg 1) has 7 impact
entries in `runs.impact`. Five are measured perf entries in the good direction:

| what | before | after | reference |
|---|---|---|---|
| locked ops per malloc+free 256 KiB pair, one thread | 4 | 0 | 0 |
| locked ops per malloc 192 KiB + realloc 2 MiB + free | 21 | 0 | - |
| 256 KiB pair, ns, Ivy Bridge timing host (booked) | 125.0 | 103.5 | 72.9 |
| 1 MiB pair, ns, same | 130.4 | 106.6 | 72.2 |
| realloc-growth triple, instructions | 1158 | 1136.5 | 516 |

The tripwire drops them by design. OPS-HONEST-INPUTS (#10281) treats a member that a continuation is stacked on
as one "whose branch never lands", and says "its continuation re-measures what carries forward". Both halves fail
here:

- The branch does land. `task/ebc-mode-types`, `-2` and `-3` are all git ancestors of `task/ebc-mode-types-4`
  (checked with `git merge-base --is-ancestor`), so leg 1's commits land with the last member. #10281's exclusion
  fits a restack or replacement, not pure stacking.
- Nothing makes the continuation re-measure. The continuation template does not ask for it, and the coordinator
  notes on -3 and -4 said "Nothing else". So -2 to -4 reported only their own increments (tooling and
  correctness entries, which have no direction and so never count as gains).

Any stacked chain whose first leg goes red for a mechanical reason loses its gain this way, so this is a systemic
defect, not one chain's.

Caveat: the numbers were measured on leg 1's base. Several heap stories have landed on next since then, so the
merged head should be recounted (locked ops: a cheap counts job) before anyone quotes these numbers as landed.

**1b. "5 stories >= 5" (the trigger).** The fifth story, EBC-MODE-TYPES-5, exists only to merge next after
`CI CONFLICT task/ebc-mode-types-4: xtask/src/main.rs`. The tripwire itself classes that red as not a failure
(`NOT_FAILURE_REDS` contains `"CI CONFLICT "`; that is why it reports 3 reds while listing 4 reasons). The story
count does not apply the same rule. The other two thresholds were not crossed: cost $19.76 < $20 and 4 legs < 8.
Without the conflict continuation, the tripwire would not have fired. The review hold now blocks that merge-only
run, and HEAP-LARGE-MODE (running) is stacked on it.

**1c. Briefs -2 to -5 carry "(to recheck on current next)" once per generation** (three times on each number in
-4's premise). Their titles nest ("continue X (continue Y (continue Z (...))))"), and -5 has the heading
"## Why it keeps going red" twice. Nothing is false here, but the brief generator is not idempotent. It costs
tokens on every run, and in a long chain it hides the one line that matters.

## 2. Cost vs gain

| run | cost | agent-h | diff | what it bought | ended |
|---|---|---|---|---|---|
| EBC-MODE-TYPES | $7.61 | 3.0 | +905/-234, 20 files | rt::thread::mode (Alone/Shared, mode::Lock, RMW helpers), Alloc token, heap large path on `M: Mode`, mode-reads and alloc-grant checks, compile-error demo; **all the measured perf gain** | red: train-owned view file edited (mechanical) |
| -2 | $5.73 | 3.25 | +251/-141 | mutex, stream-lock and readdir mode reads as types; baselined reads 26 -> 17; mutex 60.1 instr unchanged | red: review R1, 2 blocking |
| -3 | $4.56 | 2.8 | +239/-55 | RawMutex lock forms take `M: Mode`; bool-named-mode rule; futex requeue tests off a 100 ms sleep | red: review R2 at the cap, coordinator: changes |
| -4 | $1.86 | 0.85 | +194/-55 | claims class (no baseline) in mode-reads; 3 plants | R3 APPROVE; then CI CONFLICT (not its fault) |
| total | $19.76 | 9.9 | +1468/-364, 37 files | | |

- **Gain: measured** (leg 1, table in 1a), plus structural results that have no numeric direction: 9 fewer
  baselined mode reads, 4 bool lock methods gone, 2 test sleeps gone.
- **What the reds were.** Red 1 was the pipeline (a train-owned view; TRAIN-OWNED-AUTOFIX has fixed it since).
  Reds 2 and 3 were real defects in this story's own enforcement: twice a lock path could take a plain bool and
  still pass. Code review caught them, as it should. Red 4 was a shared-file conflict (the one-line check array in
  `xtask/src/main.rs`; XTASK-SPLIT is the structural fix).
- **Not a rabbit hole:** each leg was smaller than the last ($7.6, $5.7, $4.6, $1.9), the last review approved, and
  what remains is a merge.
- **What the chain did cost:** the gain has stayed off next for about 9 h, while about 6.4 agent-h went into
  scope and lint fixes added after leg 1 (see 3a and 3c).

## 3. Processes due for a rethink

**3a. Leg 1 was never code-reviewed: the largest and riskiest diff in the chain.** `code_review._base` diffs a
continuation against its parent branch while the parent has not landed. Leg 1 went red at handback-check, before
review. So R1 saw only -2's diff (base `origin/task/ebc-mode-types`), R2 only -3's and R3 only -4's. Leg 1's
+905/-234 has had no review. It includes the heap large path moving to plain loads and stores under `Alone`: an
allocator concurrency change, and the reason for the whole story. The R3 APPROVE then queued the whole stack for
CI. HEAP-LARGE-MODE is auditing callbacks on the large path and running an MT stress on this head, which covers
part of the gap, but that is a test, not a review. General fix: review a continuation from its nearest reviewed
ancestor, or from the trunk. (RULING NEEDED below.)

**3b. A mechanical red turned into a new work leg.** On the -2 brief, the coordinator wrote: "the only red is
mechanical ... restore it from the merge base". The template step under it says "Then do what the handoff lists
as the next step(s)", and leg 1's handoff listed "Migrate the baselined mode reads (stdio's Locking path first)".
So -2 (Size L, 180 calls) turned a one-command restore into a 3.25 h migration. That migration then took two
review rounds. The work was in scope for the pillar, but nobody decided to add it, and it kept leg 1's gain off
next. -5 has the same contradiction ("This run only merges" above the same step 2, with a 180-call/350k L budget).
Its risk is low only because -4's handoff says "Exact next step: Land". Rule worth adopting: a continuation for a
mechanical or conflict red is Size S and fix-only, and new scope goes in a new story.

**3c. The enforcement is lexical, so review keeps finding holes of the same kind.** `xtask/src/mode_reads.rs`
matches tokens. All three reviews found gaps of one family: a bool-taking lock form, then a baseline shared
between reads and claims. Still open, from the handoffs: the alias `use ..::Alone as A; A::assume()`, the
spacing variants `alone:bool`/`alone : bool`, and a false positive on `standalone: bool`. PRINCIPLES item 5 (owner
12-10) asks for enforcement "in code (types, crate boundaries, lint)", strongest first. -4 made claims red in every
library file except mode.rs, so library code never calls `Alone::assume`. That suggests compiling it out of the
library build: a cfg or feature that only test builds enable. A claim would then be a compile error, not a token
match. I have not checked that the workspace's feature resolution keeps a dev-only feature out of the products
build; the next migration story (#448) should check that before relying on it. The bool-name rule has to stay
lexical, but once the RawMutex forms take `M: Mode` it has little left to guard.

**3d. The tripwire counts stories created for non-failure reds** (1b) and drops the gains of stacked ancestors
(1a). Both are in `ops/tripwire.py`. Both point the review at the wrong chains: this one, and any chain that lands
through a stack.

**3e. Plants rebuild the products for check-only commands.** In -4, the two trade plants
(`cargo check` + `cargo xtask mode-reads`) rebuilt the full products with the mutant, about 400 s each (#10842).
That is E1 waste: plants whose command reads no products could skip the products build.

## 4. Recommendation

**Continue, with these changes:**

1. Release EBC-MODE-TYPES-5 now as merge-only, Size S (about 40 calls). Delete its template step 2. Add one
   counts job on the merged head: locked ops per 256 KiB pair and per realloc triple, plus the malloc
   instruction rows. Its report re-states leg 1's impact entries as re-measured, so the gain is on record when the
   chain lands.
2. Run one code-review round on leg 1, or on the whole stack against next, before or with -5's CI. It can run in
   parallel with -5 and need not block the merge.
3. Fix the tripwire accounting (1a, 1b) and the review base (3a) in the ops batch. These defects are systemic and
   will recur on every stacked chain.
4. Route the items below that are not tracked yet.

Neither stop nor rethink: the design held up under three reviews, and the remaining migrations (#448: unify
`alone()`/`__libc_single_threaded` with the sticky byte, decide the fork-child semantics) are already owed as their
own story.

## 5. Not tracked yet (E5)

- **#10559:** realloc growth from 192 KiB to 2 MiB, then free: about 21.6 us in libniji against 114 ns in the
  reference (1136 vs 516 instructions; the cost is mremap and page faults). Measured after HEAP-GROWTH-IN-PLACE
  landed (12-09). It is INFORMATIONAL only, with no owed row or story.
- **The 256 KiB and 1 MiB malloc+free pairs are still about 1.42x the reference in time** (103.5 vs 72.9 ns,
  106.6 vs 72.2 ns) after this chain. Nothing tracks the rest of the gap.
- **Item 3 of the original brief (the `Alloc<'_>` token on `TryVec`/`TryBox`, 1299 uses in 98 files).** Only
  the handoff text ("its own story") and INFORMATIONAL #10561 mention it; there is no owed row.
