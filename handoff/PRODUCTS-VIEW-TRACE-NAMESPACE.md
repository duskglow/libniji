# PRODUCTS-VIEW-TRACE-NAMESPACE: a products build's traces run outside its view (known-red #136)

Branch `task/products-view-trace-namespace`; head: see the report (handoff/reports/PRODUCTS-VIEW-TRACE-NAMESPACE.json).

## What changed and why (D-X.273)

* A gate runs `cargo xtask so` beside its tests under `tools/so_view.py`, in a new unprivileged user and mount namespace.
  The hot-text trace ran its probes there. In a foreign user namespace nscache keeps a private table (REASON_SECURE,
  by design, unchanged), so the trace lost attach/map_shared, and `init_cold_startup_functions_are_grouped` failed in
  every direct gate that ran niji-products.
* Shape chosen: **the probe runs leave the view, run by the parent**. `so_view.py` never leaves its namespaces. While
  the build runs in the view, it serves a SOCK_SEQPACKET socket the build inherits (`NIJI_SO_VIEW_OUTSIDE=<fd>`).
  `tools/hottext/runner.sh` (every trace: regen.sh, probe_text.sh, ldso_trace.sh) runs its guard through the new
  `tools/hottext/outside.py` when that variable is set. outside.py sends its arguments, cwd, environment and fds 0-2
  (SCM_RIGHTS) plus a reply socket. so_view.py runs `python3 -B <real root>/tools/hottext/guard.py <args>` in its own
  namespaces and replies `exit N` / `signal N` / `error ...`.
* Why the guard moves too, not only gdb: guard.py stops a trace whose process tree gains no CPU time. With only the
  tracer outside, it would see an idle shim and stop every healthy trace after HOTTEXT_GUARD_IDLE.
* Only `so_view.OUTSIDE` (the guard) is served. A trace whose requester dies is stopped with SIGTERM (`hang_up`), and the
  guard ends its session at its next poll, at most 5 s later. A trace still running when the build ends is stopped
  and waited for (`stop_outside`); no new one starts then. All three paths were checked by hand on the agent host:
  status, client killed mid-build, client killed at the end of the build.
* Rejected: running the whole trace step outside the view, which would take regen.sh's tree reads out of the view's
  watcher. Also rejected: building without the view whenever the trace runs; the trace runs in nearly every gate, so
  the view would rarely hold.
* Cost to attribution: the guard's, gdb's and the probe's own reads (guard.py and trace_gdb.py, both in the key) are no
  longer seen by the gate's `NIJI_SO_READS=key` watcher. The strict proof build runs without the view and still sees
  them.

## Check that cannot drift

* `xtask/src/so_cache.rs::a_build_in_its_own_view_sees_its_children_and_not_a_test_beside_it` now runs
  `run_traced` from runner.sh inside the view, with a fake tracer (HOTTEXT_GDB) that records `/proc/self/ns/user` and
  exits 3. The namespace must equal the test's own and log.rc must be 3.
* Plants (handoff/plants/PRODUCTS-VIEW-TRACE-NAMESPACE.plants): trace-in-view (the routing removed from runner.sh, so
  the trace runs inside the user namespace again), status-lost and no-outside-env.
* Layout: `niji-products::hot_text_products::init_cold_startup_functions_are_grouped` (selected by any tools/hottext
  change) checks the attach/map_shared sections are in the hot group. The gate on mei ran 2 steps at a time, so the
  products step ran in the view.

## Not changed

crates/legacy/src/nscache.rs; the gate's selection; CI; `startup_data.py`'s `perf record ... page_faults true`, which
still runs in the view (start-up only, never the name service).

## Next step

None if the gate and plants are green. If a later trace behaves differently in a user namespace and runs outside
runner.sh, route it through outside.py the same way: add its script to `so_view.OUTSIDE`.
