# HOT-TEXT-PRODUCTS-COST: why one layout target costs 75 gate step-min a day, and cut it without testing less

Id: HOT-TEXT-PRODUCTS-COST
Kind: planning (measurement first; any change it recommends is its own story)
Priority: 80
Size: M
Host: -
Model: opus
Effort: high
BUDGET: 120 tool calls / 200k
Stacked on: HOT-TEXT-COUNTS-ON-PASS (running; same test file)
Premise: GATE-TREND-1210: the start-up layout tests run for every change linked into libc.a (XTASK-AFFECTED-LAYOUT;
the rule is right). They ran in 59 of 120 story gates over 3 days and cost 86 step-min/day, at most 34.6 gate
wall-min/day. niji::hot_text_products is 74.9 of that. Median over 68 CI runs: 399 test-s in the main pass, 241 in
the native pass. One test, init_data_clusters_hold_at_every_text_phase, takes 124 s + 83 s (native) in a CI run.
The next tests take 22, 16, 15 s.

## The change
1. Per test of hot_text_products: seconds in the main and native passes over the last 10 CI runs, and what each
   long test builds or runs (how many products traces, programs, phases). Instructions or syscall counts where they
   explain the time, never wall time alone.
2. State the decision rule before measuring. A change is worth a story only if it saves ≥ 2 step-min per gate that
   selects the target, with no bound or phase tested less. Candidates: build once and share across the phases of
   the long test; split it so nextest runs the phases in parallel. A third candidate needs RULING NEEDED: in the native
   pass, run only the tests whose result depends on the harness's C library (the layout bounds measure the products,
   not the test binary). Give the evidence for each.
3. Brief the passing candidates (header format as this brief) under handoff/hot-text-products-cost/.

**Deliverable:** handoff/hot-text-products-cost.md with the per-test table and the verdict per candidate.
**JOBS:** none (planning; reads CI logs).
First line of the hand-back: COMPLETE:, INCOMPLETE: or DO NOT LAND:.
