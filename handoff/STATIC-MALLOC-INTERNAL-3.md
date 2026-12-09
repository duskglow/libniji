# STATIC-MALLOC-INTERNAL-3 (handoff)

Branch `task/static-malloc-internal-3` (stacked on `task/static-malloc-internal-2` ec26b8d3a), code head 4387ed6b9,
final head: the commit adding this note and the report. Role keke:~/w/n4.
Rulings in force: #7583 (internal allocations go through a replaced malloc), #9467 (static start-up cost accepted).

## The CI red and its cause
CI instr on the train (keke, ci-instr-6556fc0fb-1796818389): cbench_startup/startup_instr_c 2259 > limit 2237.
Cause, measured with `cargo xtask startup-pair` (keke, EPYC 7551, 3 rounds each, exact, same read-only layout):

| tree | startup_instr_c |
|---|---|
| merge base 70c0bf170 (before STATIC-MALLOC-INTERNAL) | 2261 |
| ec26b8d3a (eager static route decision) | 2285 (+24) |
| this branch, 4387ed6b9 (deferred decision) | 2263 (+2) |

The eager decision (one C call, four address compares, Rust call around it) cost every static start 24 instructions.
Note: startup-pair's scale is not CI's (the merge base reads 2261 there against CI's limit 2237).

## Change
* `runtime::start` (static) only marks the route undecided: `heap::defer_route_static`, one store (2 instructions:
  the large code model loads the address first).
* `RESERVE_LAST` gains two undecided states, `RESERVE_OPEN + 3` (before `open_own_fast`) and `RESERVE_OPEN + 2`
  (after its one subtraction); both inside the reserve's release bound and not the open state, so the fast path
  stays closed and every own allocation takes the gated path until decided.
* `heap::routed()` settles first (`settled_last`): the gated allocation path, the locale arena and the standard
  streams' reserve ask once (`settle_cold` -> `caller_alloc::family_replaced_static`); the answer is routed, or
  the undecided state minus two (closed before `open_own_fast`, open after).
* `thread::create_inner` settles before its clone (`heap::settle_route`), so the word keeps one writer at a time.
* D-X.156 record amended (records/decisions/D-X/D-X.156.toml).
* Not taken: folding the mark into `init_initial`'s static arm (0 instructions). Library allocations made before
  `init_initial` (tunables, classed, nscache, IRELATIVE run there) would then sit on the private heap and later
  reach the replacement's `free` once routed; not proven absent, so not done.

## Tests and plants
Existing `x_internal_alloc_static` (routed static program) and `s12_malloc_fails` (stdio reserve once routed).
Plants: handoff/STATIC-MALLOC-INTERNAL-3-plants.txt (never-settle, no-defer, answer-inverted).

## Jobs (keke)
All on code head 4387ed6b9 unless noted.
* static-malloc-internal-3-gate: affected ok (direct tier; conformance 49/0). FULL: the train's (csys/src/adapter/runtime.c,
  a comment-only change here).
* static-malloc-internal-3-plants: 3/3 CAUGHT (results in handoff/STATIC-MALLOC-INTERNAL-3-plants.txt).
* static-malloc-internal-3-conf: x_internal_alloc_static + s12_malloc_fails, 2 passed.
* static-malloc-internal-3-pair1 / -pair2 (a50503ddd, same code as 4387ed6b9): the table above.
* static-malloc-internal-3-counts: RED, no counts: `cargo xtask bench` (release profile) stops on the layout contract
  WINDOW-BIN-BYTES: "mode tool: 3 windows of 65536 bytes > windows-release 2".
* static-malloc-internal-3-oldbench: the same bench build on ec26b8d3a holds all 13 contracts (tool 2/2). So this
  branch causes the layout red; the CI bench would stop on it too. NOT READY TO LAND.

## The open red: WINDOW-BIN-BYTES (release profile, mode tool)
Release window bin 0 grew from 63176 bytes (headroom 1336; old head) to 64299 (headroom 213); its tool members then
spill, and tool now runs in bins 0, 1 and 2 (old: 0 and 2). The sorted-index prefixes renumber (the start-up member
`niji_link_family_replaced_static`, 85 bytes, left the start trace), so diff by section name, not by line.
Files on keke: old ~/work/STATIC-MALLOC-INTERNAL-3/old/target/product/release/layout-bins.tsv, new
~/w/n4/target/product/release/layout-bins.tsv (scratch script ~/work/... not kept; `sort`+`comm` on the name column).
Suspects: `settled_last` inlined into `routed()` at its callers (locale `Glue::slice`/`value`, `rust_alloc_gated`,
`routed_reserve`) and `settle_route` in `create_inner`; `settle_cold` and the C helper now traced in every mode that
allocates. Candidate fix: keep the inlined part to one compare and a call (e.g. `routed()` out of line in the locale
arena, or the undecided test folded so only `settle_cold` carries the work), then check bin 0 headroom.

## Exact next step
1. On keke n4: strip the sorted prefixes from both layout-bins.tsv files and diff bin 0 by section name and bytes; find
   what grew ~1.1 KiB.
2. Shrink it (candidates above), re-run `cargo xtask bench --build-only --niji-only --only cbench_startup` until all
   13 contracts hold, then a counts job (`cargo xtask bench --counters-only --niji-only --runs 1 --count-runs 3 --only
   cbench_startup`) for startup_instr_c on CI's scale (limit 2237), and startup-pair vs ~/work/.../base (target +2 or
   less).
3. Re-run gate and plants on the new head (plants file unchanged unless the planted lines move).
