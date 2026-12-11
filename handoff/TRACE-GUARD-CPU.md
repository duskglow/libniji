# TRACE-GUARD-CPU: a build-time trace is ended for hanging, never for running on a busy host

Branch `task/trace-guard-cpu`, head: see the report (handoff/reports/TRACE-GUARD-CPU.json). Host keke, role r1.

## The change

`tools/hottext/runner.sh` ran every trace (regen.sh, probe_text.sh, ldso_trace.sh: every trace of the package
build goes through `run_traced`) under `timeout 900`, a wall-clock limit. It now runs each one under
`tools/hottext/guard.py`, which runs the trace in its own session and watches the CPU time of the session's whole
process tree (gdb and its inferior, live and reaped):

| guard | default | ends | why this number |
|---|---|---|---|
| no CPU progress | 180 s of wall time with no CPU gained | a blocked trace (deadlock, a read that never returns) | a runnable trace gains CPU every scheduling period however loaded the host; in the reproduction below (~30 traces on 1 CPU) every trace kept progressing; 3 minutes keeps a real hang caught within minutes |
| CPU ceiling | 600 CPU-s | a spinning trace | measured worst: 104.2 CPU-s for one trace under the reproduction's contention (below; 44-59 CPU-s for traces that ended early, HOT-TRACER-COST-2: at most 61.7 G instructions, about 65 CPU-s): 5.8x margin; HOT-TRACER-INT3 cuts traces 19-23x, so the margin grows |
| wall backstop | 4 h (monotonic clock) | a trace that creeps without ending | 138x the worst measured trace's CPU: only a pathological host or a slow-burn loop reaches it |

Limits are environment knobs (`HOTTEXT_GUARD_IDLE`, `_CPU`, `_WALL`, `_POLL`, default poll 5 s) for tests. An ended
trace gets one line in its log, `trace guard: <reason>; <CPU-s> in <wall s>; the trace is ended`, exits 124, and
`traces_wait` prints the log's tail, so the build fails with the reason. Ending kills every process of the
session (an inferior left under a killed gdb would stay stopped). SIGINT/SIGTERM/SIGHUP to the guard end the trace
the same way (the session no longer gets terminal signals; `timeout` also forwarded them).

## Reproduction (keke, fast-profile products of de737ac7d, real regen.sh, all traces at once, CPUQuota=100%)

The snapshot's failure is many traces on a saturated host. A scope capped at one CPU, with `HOTTEXT_JOBS=40` so every
trace runs at once, gives each trace ~1/30 of a CPU without loading the host (scratch script, not committed).

| runner | regen rc | wall | scope CPU-s | outcome |
|---|---|---|---|---|
| base (`timeout 900`) | 1 | 971 s | 1102.9 | `trace failed (rc 124): .../gdb.10.log`: the snapshot's failure |
| guard.py, first version (a /proc scan every poll; 40fd62543) | 0 | 1940 s | 2187.1 | every list written |

Per-trace CPU (gdb plus reaped inferior, user+sys, through a `HOTTEXT_GDB` wrapper), first-version run: 25 traces,
44.1-104.2 CPU-s (names.8 the worst), 1592.8 in all. The final guard (member lookup every poll, session rescan every min(60 s, IDLE/3)) was not rerun through the reproduction: two attempts were killed to free the role tree for the final gate; the member lookup and rescan are covered by the xtask test (the slow fake burns its CPU in a child) and the no-rescan plant. Under contention a trace costs more CPU
than alone (up to 1.7x the 61.7 G worst of HOT-TRACER-COST-2), which the ceiling's margin covers.

Guard cost: a whole /proc scan costs 23.4 ms of CPU on keke (870 processes); reading one known member's stat
0.05 ms. The first version scanned every poll (about 29 traces x 388 polls x 23 ms = ~260 CPU-s in the run above,
on a host that is loaded by definition); the final one reads only the members it knows each poll and rescans the
session every min(60 s, IDLE/3) (about 29 x 32 x 23 ms = ~21 CPU-s for the same run; estimate from the two
measured unit costs).

## Other wall-clock guards near the package build (brief item 2)

* On the package build path (debian/rules -> tools/deb/build.sh -> `cargo xtask so` -> regen.sh): `runner.sh`'s
  `timeout 900` was the only one (debian/rules, build.sh, so.rs, canon_host.sh, startup_data.sh, ldso_trace.sh and
  probe_text.sh have none; the last two use run_traced, so they are guarded now).
* Not on that path (snapshot verification steps in tools/deb, run after the build): `timeout 60` around single small
  programs (check.sh, check-system.sh, root-system.sh, inside.sh, swap-cmds.sh: a static hello, ldd, locale, a
  chroot command; milliseconds of CPU, so load alone would need a slowdown of thousands of times), `timeout 120/300`
  around gdb symbol lookups and a gnat1/gcc-14 compile in check-system.sh / dbg-cmds.sh (seconds of CPU; margin
  not measured), parity.py's `urlopen(timeout=120)` (network, not load). Left as they are; listed, not changed.
* The snapshot driver itself is in liella-ops (read-only for this story); not inspected for guards.

## Tests and plants

`xtask hottext::tests::trace_guard_ends_a_hung_trace_and_never_a_slow_one` (no spec clause: build tooling):
fake tracers through HOTTEXT_GDB: hung (sleep with a child in the session: ended, child killed, wait fails with
"no CPU progress"), slowed (CPU bursts 0.5 s apart for 7 s against a 3 s idle window: completes), spinning (CPU
ceiling), past the wall backstop. Plants: handoff/TRACE-GUARD-CPU-plants.txt (8), job trace-guard-cpu-plants-5. Gate: trace-guard-cpu-gate-5 (direct tier; gate-3 on the content before the last comment fix: 892 passed, 0 failed, only lab-names static red, fixed).

## TRACE-GUARD-CPU-2 (continuation; branch `task/trace-guard-cpu-2`, mei role s1, Skylake-SP)

No code change: guard.py, runner.sh and the test are the ones gate-5 and plants-5 (keke) proved at d747422a7;
this run measured what the first one left open, on the final guard (guard.py sha256 9c569a81c84d), with
`~/work/TRACE-GUARD-CPU-2/repro.sh` (the same reproduction, with the tree and products as arguments and
`BASE_RUNNER=` for the before run).

| job (mei) | products | scope | runner | regen rc | wall | per-trace CPU-s (25 traces) |
|---|---|---|---|---|---|---|
| trace-guard-cpu-2-repro-fast-2 | fast (s1) | 1 CPU | guard | 0 | 546 s | 14.8-31.5, 519.2 in all |
| trace-guard-cpu-2-repro-release-2 | release (copied from s3, built 12-10 22:39) | 1 CPU | guard | 0 | 434 s | 12.6-24.7, 405.2 in all |
| trace-guard-cpu-2-repro-old-25 | release (same copy) | 1/4 CPU | base `timeout 900` | 1 (`trace failed (rc 124)`, gdb.10, as on keke) | 1081 s | - |
| trace-guard-cpu-2-repro-new-25 | release (same copy) | 1/4 CPU | guard | 0, every list written | 1541 s | 10.4-20.3, 345.5 in all |

* Release-profile traces (what the package build traces) cost less than fast ones: worst 24.7 CPU-s on Skylake-SP,
  so the 600 CPU-s ceiling stands (decision rule set before the run: keep it if the worst is under 300).
* A whole 1-CPU run takes 546 s on mei against 1940 s on keke (about 4x per trace), so a 1-CPU scope on mei never
  passes 900 s: the before/after pair uses a quarter of a CPU.
* Guard cost, measured (it replaces the earlier estimate): guard.py over 60 s of an idle child uses 0.09 CPU-s
  (0.01 of it Python start-up), about 1.3 ms per second of wall time per trace, mostly the once-a-minute `/proc`
  rescan (strace: ~11,000 syscalls per scan on a ~1,150-process host). 25 traces add ~3% of one CPU while they
  run: noise on a saturated many-CPU host, visible only inside an artificial quarter-CPU scope. Not changed.
* The limits are now decision D-X.227 (`records/decisions/D-X/D-X.227.toml`; the plan table is regenerated by
  the train).

## Open

* Next step: none beyond landing.
