# TRACE-LAYOUT-REPRODUCIBLE: one source, one libc.a and libc.so.6 layout

Branch task/trace-layout-reproducible (base origin/next 89f60d855). Code: tools/hottext/trace_gdb.py; test
`init_fork_trace_follows_the_child_in_every_class_run` (crates/products/tests/image/hot_text_products.rs, extended);
record D-27.118; plants handoff/trace-layout-reproducible-plants.txt. Role keke:~/w/n4 (Zen 1). Scripts in
keke:~/work/TRACE-LAYOUT-REPRODUCIBLE (rep.sh: N traces of each fork mode on one build; gate.sh; counts.sh).

## Cause (the premise holds; the mode is forkmt / forkmt-parent, not fork)

Snapshot 2026-12-12.1 (shiki debs/root): ref-coexist.log differs from the other builds in libc.a window bin 1
(61212 vs 61276 bytes, fillers 2/4264 vs 2/4166) and libc.so.6 bin 2 (65450 vs 65514 bytes, 1 filler vs 0, hot group
517 vs 516 members): the same sections, 64 bytes of in-bin order. Reproduced at trace level on one release build
(rep1): `page_faults fork` x12 gave 1 list; `forkmt` x12 gave 12 different lists, `forkmt-parent` x12 gave 12, all
with the same set of 159 names. The varying entries are the second thread's start (`niji_boundary::thread::entry`, its
`sigprocmask`, `niji_machine_move_mid`, `niji_machine_call3`, `park`, `read`) interleaved with the main thread's
`fork` path: the tracer resumed every thread at every stop, and first-touch order is global.

## Change

gdb `scheduler-locking on` after `starti` of every run: only the stopped thread resumes; a created thread stays at
its first instruction for the trace. A stop from another thread than the one resumed fails the trace by name (the
followed fork child excepted). After (rep2, same build): forkmt x12 and forkmt-parent x12 each byte-identical (148
names: the second thread's start-up path is gone; no fault bound of either mode counts it); fork x12 identical to
before. The test now traces forkmt twice and requires byte-identical lists.

## Not redone

10 builds of b5279f59f: the trace-level reproduction above names the entries and the mode at higher resolution
(12 of 12 differ) at a fraction of the cost; the 10-build bar is run on the fixed head (counts job).

## Jobs (keke)

* trace-layout-reproducible-rep1 / -rep2: the trace-level reproduction before / after (rep.sh).
* trace-layout-reproducible-plants: 2 CAUGHT. lock-off (locking removed): the mutant's own products build fails
  on the tracer's check. race-back (locking and check removed): products build; the test's two forkmt traces differ.
* trace-layout-reproducible-gate (PENDING at hand-back): precheck and direct tier passed; then `cargo xtask test`
  and the release `so` + `nextest --test hot_text_products` (§9).
* trace-layout-reproducible-counts-2 (PENDING at hand-back): base release build (89f60d855), then 10 release builds of
  the head in a copy of the role tree (no products, NIJI_SO_CACHE=0 each: trace re-run every time; cargo's own
  objects warm), the layout lines and sha256 of libc.a and libc.so.6 compared ("== distinct" lines in its log: both
  must say 1), base-vs-head layout diff, `cargo xtask startup-pair` base vs head.
* Superseded: trace-layout-reproducible-counts (killed while waiting for the gate; its base build is reused).

## Open questions

The forkmt lists no longer hold the second thread's start-up path, so those functions lie in the hot group only
when another probe runs them. The release hot_text_products bounds (gate) and startup-pair (counts-2) judge that.

## Next step

Read the two pending logs: gate rc 0; counts-2 "distinct layouts: 1", "distinct libc.a+libc.so.6: 1" and
startup-pair no row slower. Then land.
