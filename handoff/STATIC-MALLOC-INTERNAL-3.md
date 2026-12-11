# STATIC-MALLOC-INTERNAL-3 (handoff)

Branch `task/static-malloc-internal-3` (stacked on `task/static-malloc-internal-2` ec26b8d3a), code head 7e9212750,
final head: the commit adding this note and the report. Role keke:~/w/n4.
Rulings in force: #7583 (internal allocations go through a replaced malloc), #9467 (static start-up cost accepted).

## The CI red (leg 1) and its cause
CI instr on the train (keke, ci-instr-6556fc0fb-1796818389): cbench_startup/startup_instr_c 2259 > limit 2237.
Measured with `cargo xtask startup-pair` (keke, EPYC 7551, 3 rounds each, exact, same read-only layout):

| tree | startup_instr_c |
|---|---|
| merge base 70c0bf170 (before STATIC-MALLOC-INTERNAL) | 2261 |
| ec26b8d3a (eager static route decision) | 2285 (+24) |
| 4387ed6b9 (deferred decision) | 2263 (+2) |
| 7e9212750 (this leg) | not measured |

The eager decision cost every static start 24 instructions. Note: startup-pair's scale is not CI's.

## Change (leg 1, 4387ed6b9)
* `runtime::start` (static) only marks the route undecided (`heap::defer_route_static`, one store).
* `RESERVE_LAST` has two undecided states (`RESERVE_OPEN + 3` before `open_own_fast`, `+ 2` after); the fast path
  stays closed until decided. `heap::routed()` settles first (`settled_last` -> `settle_cold` ->
  `caller_alloc::family_replaced_static`). `thread::create_inner` settles before its clone. D-X.156 amended.

## Leg 2 (7e9212750): the release layout red WINDOW-BIN-BYTES
Cause: with the route undecided, the first own allocation after `open_own_fast` found the fast path closed and ran
`rust_alloc_gated` (1286 bytes, the heap's whole general path), now traced into window bin 0 in 9 modes
(63176 -> 64299 bytes); tool spilled to 3 windows. Fix: the closed branch of `rust_alloc`/`rust_alloc_zeroed` calls
a small cold `rust_alloc_closed` (84 bytes): settle an undecided route, and if that opens the fast path, take it
again; otherwise `rust_alloc_gated` as before. The undecided test is one helper `undecided(v)`.
Result (static-malloc-internal-3-bench2): all 13 layout contracts hold; tool 2/2; bin 0 60455 bytes.
The never-settle plant now targets `undecided` (both decision sites). A plant on the retry itself would be
equivalent (a routed or closed state falls through to `rust_alloc_gated` either way; only the trace changes, which
the layout contract checks).

## Jobs (keke), on 7e9212750
* static-malloc-internal-3-bench2: release bench build, 13/13 layout contracts hold.
* static-malloc-internal-3-gate2: affected direct tier; still running at hand-back (PENDING JOBS).
* static-malloc-internal-3-plants2: 3/3 CAUGHT (handoff/STATIC-MALLOC-INTERNAL-3-plants.txt).
* Counts NOT run this leg (deadline; the gate held the n4 tree): startup_instr_c on 7e9212750 is unmeasured. The first own allocation of a static start now passes rust_alloc_closed then the fast path (leg 1: rust_alloc_gated); its count is not measured.
Superseded (leg 1, older heads): static-malloc-internal-3-gate, -plants, -conf, -pair1, -pair2, -counts (RED layout),
-oldbench.

## Not taken
Folding the mark into `init_initial`'s static arm: library allocations before `init_initial` would sit on the
private heap and later reach the replacement's `free` once routed; not proven absent.

## Exact next step
If gate2 is green: a counts job on keke n4 (`cargo xtask bench --counters-only --niji-only --runs 1 --count-runs 3 --only cbench_startup`, limit 2237) and startup-pair vs ~/work/STATIC-MALLOC-INTERNAL-3/base (pair2.sh); the CI instr job checks the same limit. Red: fix what it names.
