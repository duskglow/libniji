# REVIEW-STATIC-MALLOC-INTERNAL: is chain STATIC-MALLOC-INTERNAL a rabbit hole?

Independent review, 2026-12-10, of the chain STATIC-MALLOC-INTERNAL, -2, -3 (-4 started at the same minute as
this review). Sources: the ops log of each member, the first and latest briefs, the three hand-off reports on their
branches, the -3 hand-off note, the code diff of `task/static-malloc-internal-3` against its merge base, ops
status/owes/digest and the LOG tail. No measurement was run for this review (planning story); every number below
is quoted from those records, with its source.

**Verdict: continue with a named change, for one run only (-4). Most of the work is done and part of the remaining
problem is a shared one. The chain has one real gain. Two of its four "measured gains" repair its own
regressions. Its final head still has one unexplained start-up cost and one very likely one.** Stop rule below.

## What the chain is

Ruling #7583 (owner, 11-22): library-internal allocations go through a replaced malloc, except pre-allocator
loader allocations and documented exceptions. Dynamic programs got this from INTERNAL-ALLOC-ROUTING. This chain
does the static case: a program linked against libc.a that defines malloc/calloc/realloc/free.

Code against the merge base 70c0bf170: 10 files, +286/-23, of which 128 lines are the conformance test
`x_internal_alloc_static.c`. The rest is about 140 lines of code across heap.rs, caller_alloc.rs, stdio.rs,
thread.rs, runtime.rs, the C adapter and a link pass in `xtask/src/so.rs`.

## Premise check (the tripwire's numbers)

| claim | finding |
|---|---|
| 8.7 agent-hours | Correct: 2.5 h (run 1) + 2.85 h (-2) + 3.35 h (-3, two legs) = 8.7 h; last 24 h only -3 (3.4 h). |
| 3 runs, 3 continuations | The brief says 3 runs, the digest says "lifetime 4 runs, last 24 h 2 runs". The difference is the -3 refresh leg or -4, counted differently in the two places. Minor. |
| 3 reds | All three are real and each has a cost the chain itself caused. Two of them also hit start-up bounds that systemic alerts already name (details below). None was a hand-back-mechanics red. |
| 4 measured gains | **Overstated.** Measured against next, only one is a gain. "s12_malloc_fails 0 -> 1 passing" fixes a conformance test that run 1 broke; next passes it. "WINDOW-BIN-BYTES 3 -> 2 windows" and "bin 0 64299 -> 60455 bytes" fix a layout red that -3 leg 1 caused. The real gain is run 1's "opendir 0 -> 3 calls routed", plus coverage (1 conformance test, 5 plants). |

The three reds:

1. **Run 1, CI red: conformance s12_malloc_fails.** The chain's own bug (-2's report): once allocations were
   routed, a standard-stream slot went to the program's refusing malloc with no reserve fallback. The direct gate
   on 5fcef20db was green, so it missed a conformance test on the path the change touched. Why was never
   established (-2 informational).
2. **-2, CI red: startup_instr_c 2259 > 2237.** The chain's own cost: +24 instructions per static start
   (startup-pair, merge base 2261 -> 2285, flag #9888). The coordinator had already accepted this cost (#9467,
   12-09 02:20Z), but the limit in `bench/instr_limits.tsv` stayed the same. So the acceptance had no effect, and
   -3 spent a run removing a cost that had already been "accepted".
3. **-3, CI red: init_dynamic_empty_main bound + release-profile start-up check.**
   - The release step: trains 1164-1166 failed it whatever their contents. RELEASE-WINDOWS-HEADROOM fixed that.
     Not the chain's fault.
   - The dynamic bound: per #9956 (coordinator, train 1167), next 147965 -> next + -3 150361, **+2396 instructions
     on the dynamic empty main**. That lands on the bound LD-ELF-VIEW-ONCE-2 tightened (1.3969) in the same train.
   - The chain's code is meant to run only on the static path (`defer_route_static`, `settle_cold`, the
     `ROUTE_FAMILY` link pass apply to libc.a). So a 1.6% rise in the dynamic start is unexplained. No member ever
     measured the dynamic start.

## Cost vs gain

- **Cost:** 8.7 agent-hours, 3 CI reds, 3 continuations. The red trains took about 70 train-minutes and about
  49 GB written (25 min/17.1 GB, 25 min/17.8 GB, 20 min/14.4 GB). There was collateral too: -2's +24 rode trains
  that turned other stories red (GATE-VARIANT-BUILD-OVERLAP-2 #9793; LIBM-POWL-ON-CORES-2 #9783 lists it among the
  unrelated trains red on the same row).
- **Gain:**
  - Measured: one behaviour. A static program with its own allocator now sees libc.a's internal allocations
    (opendir 0 -> 3 calls).
  - Run 1 found that results the caller owns already went through the program's allocator, with no foreign frees.
    So before the chain, the gap affected fidelity (an allocator that counts or accounts misses the library's
    internal buffers), not correctness.
  - The users are few: static linking against libc.a with a replaced allocator.
  - Nothing has landed yet.
- **Ratio:** high cost for a narrow fidelity gain. The cost is not runaway, though. Each continuation fixed a
  different, specific red. The code converged (eager decision -> deferred -> closed-path retry). This is not a
  rabbit hole in the sense of "no progress"; it is an expensive way of discovering one start-up bound per run.

## Premises that look false

- **"4 measured gains" (tripwire, digest):** two of the four repair the chain's own regressions (above).
  `runs.impact` gives a repair, whose `before` is the chain's own earlier head, the same weight as a gain whose
  `before` is next. The tripwire's gain count therefore understates how much of a chain is self-repair.
- **#9467 "static route cost accepted":** the static start bound stayed in force, so the acceptance could not
  hold. A cost acceptance that does not name the bound it moves (and get the owner's yes for the ratchet, owner
  12-09 05:51Z "ratchet unchanged") is not an acceptance.
- **-4 brief, "Nothing in the route decision may run on either start path":** correct as a target. It does not
  name the two facts that make it hard:
  - -3's handoff measured the deferred decision at **+2** on static start (one store; folding it into
    `init_initial` was judged unsafe). Per LOG 12-09 17:55Z, next reads 2236 against the 2237 limit on the Zen 1
    host. So +2 is very likely red again unless next's figure has moved or the 2 instructions are offset.
  - The +2396 on the dynamic start has no known cause in the chain's code. -4 has to find it (count base vs head
    on the dynamic empty main, then narrow by commit) before it can make it zero.
- **The -4 branch is stale:** it stacks on -3, whose merge base is 70c0bf170 (12-08 20:23Z), 468 commits behind
  next. Start-up numbers measured on the branch alone are not the train's numbers (LD-ELF-VIEW-ONCE-2 alone moved
  the dynamic start by about -15.6k). -4's own brief asks for counts "against the current next"; that only works
  on next + branch.

## Processes due for a rethink

1. **Start-up bounds are found one per CI train (E1, E3).** Each red surfaced a different start-up check:
   conformance, then the static instruction limit, then the dynamic bound plus the release layout. Each check
   could have been run by the agent in minutes on the role. -3 leg 1 did find the layout red itself.
   - Proposal: when a diff touches start-up or allocator files (runtime, heap, thread init, the C adapter,
     `so.rs`), handback-check requires one counts job on next + branch covering startup_instr_c at CI scale, the
     dynamic empty-main ratio and the release layout contracts.
   - -4's brief asks for this by hand; a check makes it structural.
2. **Near-zero-headroom bounds (E1):**
   - The digest has two open SYSTEMIC alerts: startup_instr_c red in 12 stories in 3 days, and
     init_dynamic_empty_main in 4 stories (including this chain). startup_instr_c has 1 instruction of headroom.
   - The ratchet is the owner's choice and this review does not argue it. But with 1 instruction of headroom,
     every story that touches static start pays a CI red to learn its delta. The fix for that is the item 1 check,
     not loosening the bound.
   - startup-pair's scale (base 2261) is not CI's (2236/2237, #9888). So locally an agent can only see deltas,
     unless it uses the CI-scale counts command the -3 handoff names.
3. **A tripwire review runs alongside the run it reviews (E4):** this review and -4 were admitted in the same
   minute, so its findings cannot shape -4's spend. When a tripwire fires, the next continuation should wait for
   the review (about an hour), or the review should be briefed into the continuation.
4. **`runs.impact` repairs counted as gains (E3, E4):** have `ops`/handback-check tag an impact whose `before` comes
   from the same chain as `repair`, and leave repairs out of the tripwire's gain count.
5. **Affected selection missed s12_malloc_fails (E1):** the direct gate was green on run 1's head and CI failed a
   conformance test on the changed path. Nobody routed it. It belongs with the affected-coverage work.

## Recommendation

**Continue with a named change: -4 is the last run in this form.** The coordinator should pass these to -4 by
`ops tell` (owe #381: notes by tell, not draft edits):

1. Merge or measure on next + branch first. Count the dynamic empty main for base vs head and find the +2396
   before changing anything else.
2. Get startup_instr_c at CI scale on next + branch. A residual +2 on a 1-instruction headroom is a red: offset
   it in the same change, or bring the measured number to the owner (ratchet).
3. Stop rule: if -4 cannot show **0 on both start paths** (static at CI scale, dynamic empty main) with the
   existing bounds, it hands back without a gate and the chain stops. The choice then goes to the owner (below).

If it stops, there are two alternatives. Both are cheaper than a -5 of the same kind:

- **(a) Documented exception.** Record static programs as a documented exception under #7583. The ruling itself
  allows documented exceptions. A differences row would say the library's internal allocations in a static
  program stay on libniji's heap. Shelve the branch.
- **(b) A link-time decision (RETHINK, design note first).** The question "did the program define the family" is
  fixed when the static program is linked. ELF archive and weak-reference semantics may let the linker answer it,
  at 0 instructions per start. One possible form: libc.a's family in its own archive member that also defines a
  marker, with the library reading the marker through a weak reference. Partial replacement (a program defining
  malloc and free but not calloc) and the existing `__niji_libc_<name>` aliases would need working through. This
  is a hypothesis from the linker's documented behaviour, not a measured design.
