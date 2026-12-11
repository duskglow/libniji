# STATIC-MALLOC-INTERNAL-2 (handoff)

Branch `task/static-malloc-internal-2` (stacked on `task/static-malloc-internal` 867df1cdc), code head fea105bdc,
final head: the commit adding this note and the report. Role keke:~/w/r1.
Rulings in force: #7583 (internal allocations go through a replaced malloc), #9467 (static start-up cost accepted).

## The CI red and its cause
CI gate on 867df1cdc (mei, ci-gate-f4e3c5a17-1796783411) failed one test: conformance `s12_malloc_fails`, exit 56
(the first `printf` to a pipe). Reproduced on keke. A probe (static, the family logging every call once it refuses)
showed one 728-byte request per standard stream and then the failure: the stream's slot. D-12.17 takes the
standard streams' slots from the heap, falling back to the 64 KiB reserve. Once routed (#7583, and since
STATIC-MALLOC-INTERNAL a static program with its own family is routed), `routed_alloc` sends the slot to the
replacement and never falls back, so a program whose malloc refuses could not use stdout/stderr at all. The same
gap applies to a routed dynamic program (shared code path; not probed separately).

## Change (fea105bdc)
* `heap::routed_reserve(size)`: 16-aligned reserve block, only when routed (0 otherwise; unrouted allocations reach
  the reserve by themselves).
* `stdio::new_slot` (Source::Library, i.e. the standard streams only): if `TryBox::new` fails, the slot is placed in
  `routed_reserve` through the existing `conv::fresh_value` (proof comment widened). Standard-stream slots are never
  released (fclose keeps them), so a reserve block never reaches the replacement's `free`.
* Every other routed allocation still fails as the replacement decides (D-X.156 unchanged).
* D-12.17 record amended (records/decisions/D-12/D-12.17.toml; the plan view is train-owned).
* Tests: existing `s12_malloc_fails` covers it (it was the red); no new test file.

## Jobs (keke)
static-malloc-internal-2-conf2 (s12_malloc_fails + x_internal_alloc_static: 2 passed), static-malloc-internal-2-gate,
static-malloc-internal-2-plants (handoff/STATIC-MALLOC-INTERNAL-2-plants.txt). precheck GREEN on fea105bdc.
Affected list: FULL escalation for csys/src/adapter/runtime.c and xtask/src/so.rs (from STATIC-MALLOC-INTERNAL):
FULL is the train's.

## Open / not done
* Why the first run's direct gate (green on 5fcef20db) did not catch s12_malloc_fails is not established
  (selection or build state); this run's direct list selects it through conv.rs.
* Static start-up cost stays uncounted (ruling #9467 accepted it).

## Exact next step
Nothing: gate green (affected: ok, conformance 154/0), plants 2/2 CAUGHT, on code head fea105bdc.
