# TRACE-FORK-EVERY-CLASS: the build's fork traces follow the fork child in every class run

Branch task/trace-fork-every-class (base origin/next ec7e27b3f). Code: tools/hottext/trace_gdb.py; test
`init_fork_trace_follows_the_child_in_every_class_run` (crates/core/tests/hot_text_products.rs); record D-27.117.
Role mei:~/w/s1 (Skylake-SP). Scripts in mei:~/work/TRACE-FORK-EVERY-CLASS (counts.sh = the HOT-TRACER-INT3 wrapper
adapted to a variant and a profile; rows.sh = the fork rows; after.sh = both; probe/ = the gdb probes).

## Cause (the premise was half right)

The earlier finding ("gdb reports no fork event in a run after a run that followed a fork child") is not gdb's fork
reporting. Plain gdb 15.1 on a static test program follows the child in every run. What happens: following a child
makes the child's inferior gdb's current one, and that inferior has none of the per-inferior settings the tracer
gave its own (arguments, environment, cwd). Probed (probe/g.c): run 2 and later ran with argc 1, the host's 22
environment variables and the host's cwd. So `page_faults fork`'s later class runs ran its usage path (fprintf,
malloc, memcpy, exit) with the build host's environment and never forked. `p_fork` (no arguments) did fork in every
run, with the host's environment and cwd.

## Change

* `home_inferior()` at the start of every run: select the inferior the settings went to and remove the exited ones.
* A follow-child run that sees no fork fails the trace in every class (it was the first run only). Each follow-child
  run prints `trace_gdb: class <c>: <n> fork(s) followed, <m> functions`; the new test traces `page_faults fork` over
  base-erms,base (any x86-64 host runs both) and requires a followed fork in both runs.
* `symbol-file` (no argument) after `file`: gdb re-read the program's symbols for every child it followed (release
  page_faults fork trace 9.9 G -> 33.0 G with the fix alone). `file -readnever` only got to 25.3 G. The tracer takes
  every address from nm, so it holds no gdb symbols: 2.0 G, names identical.

## Measured (mei, NIJI_SO_CACHE=0 `cargo xtask so`, old = origin/next's tracer, same tree)

| what | old | new |
|---|---|---|
| tracer instructions:u, all 29 processes, fast | 55.72 G | 50.60 G |
| same, release | 404.19 G | 203.32 G |
| page_faults fork trace fast / release | 1.79 / 9.85 G | 1.85 / 2.04 G |
| p_fork trace fast / release | 1.93 / 9.88 G | 1.85 / 2.04 G |
| page_faults fork trace names (fast) | 163 | 76 |

Lists: hot-text.list, startup-text.keys, probe-text.keys, startup-data.keys, ldso.*.names byte-identical in
both profiles; hot-text.signatures differs only in the fork mode (no longer on exit-path functions). Products the same:
libc.so build id unchanged. Fork rows, 101 runs, ASLR off, medians (min-max), old = new in each profile:
dynamic forkrow under execcount --loader (loader proved): parent fast 148039 instr (148038-148040), 74 faults
(73-74); release 135881 (135880-135882), 68-69 faults; second fork child fast 326 instr (326-327), 5 faults;
release 336 (336-337), 5 faults; static page_faults fork child 5 faults (5-5) in both. No row improves: the
functions the later runs added were in the list already from other probes, and the other classes' child paths add
no new function.

## Jobs (mei)

* trace-fork-every-class-gate: direct tier, rc 0 (hot_text_products with the new test; its near-edge warnings are
  the base's: fork child 5 faults).
* trace-fork-every-class-plants-3: 2 CAUGHT (handoff/trace-fork-every-class-plants.txt). fork-home (the inferior
  selection deleted) is caught by the build's own trace (never forked in the run of class v3); fork-home-test also
  deletes that check, the products build, and the new test alone fails (its run followed no fork child).
* trace-fork-every-class-counts-final: after.sh on the code head (both profiles, rows, identity).
* Superseded: counts-after (first fix only, before the symbol drop: release 451.1 G), plants (never started; cancelled),
  plants-2 (one plant, earlier head).

## Not to redo
The cause probe, the readnever/symbol-file comparison and the identity check (after.sh re-runs it).

## Next step
Land after the gate and the plants on the final head are green.
