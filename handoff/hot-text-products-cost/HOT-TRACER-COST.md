# HOT-TRACER-COST: why one trace_gdb.py run costs 26 G instructions where the plain run costs 0.45 G

Id: HOT-TRACER-COST
Kind: planning (measurement first; any change it recommends is its own story)
Priority: 70
Size: M
Host: -
Model: opus
Effort: high
BUDGET: 100 tool calls / 200k
Stacked on: -
Premise: HOT-TEXT-PRODUCTS-COST (handoff/hot-text-products-cost.md, keke job hot-text-products-cost-counts): each
`gdb -nx -batch -x tools/hottext/trace_gdb.py` run of the `page_faults` probe (9,100 functions, 177 run) took
18.5-22.1 s and 26.0-27.4 G user instructions. The same probe run under gdb without the tracer took 0.29 s and
0.45 G. `set breakpoint always-inserted on` is already set, and kernel instructions are 6% of the test's total, so
breakpoint reinsertion and ptrace traffic are not the main cost. The 4 traces are 85% of the slowest products test
(≈ 200 CI test-s per gate that selects it). The build's trace-at-build runs the same tracer over every page_faults
mode and the interpreter; its share of the `so` step is not measured.

## The change
1. Measure, with counts: one trace (mode `true`) under `perf record -g` (gdb and its embedded Python) and
   `perf stat`. Where do the 26 G go: breakpoint creation, location resolution, the per-stop Python handlers, the
   pool logic (trace_gdb.py around lines 416-540), or gdb's own per-breakpoint work at fork, exec or stop? Also
   instructions against the number of breakpoints (e.g. 1k, 3k, 9.1k addresses) to see whether it is linear or
   worse.
2. Measure the build's side: the wall and instructions of trace-at-build inside `cargo xtask so` (add a `step:`
   line if there is none), per mode, on one host.
3. State the decision rule before measuring. A follow-up is worth a story only if it cuts trace instructions ≥ 5×
   with the same traced function set (byte-identical names/addrs output on the 4 modes of the test and every
   build mode). Candidates come from step 1's profile. Any one that changes what is traced needs a RULING
   (GATE-HONEST-METRICS #8133: the test checks an independent trace of the final products).
4. Brief the passing candidates (header format as this brief) under handoff/hot-tracer-cost/.

**Deliverable:** handoff/hot-tracer-cost.md: the profile, the build-side numbers, the verdict per candidate.
**JOBS:** counts (the profiling job).
First line of the hand-back: COMPLETE:, INCOMPLETE: or DO NOT LAND:.
