# HEAP-ADDRSPACE-RECHECK-3 (issue #21: the cross-class spill, D-3.34): handoff

Branch `task/heap-addrspace-recheck-3` (continues `-2` and `-1`; their handoffs hold the probe table, the accounting and
the spill's design; not redone). Build role keke `~/w/n4` (Zen 1). Scratch on keke: `~/work/HEAP-ADDRSPACE-RECHECK-3/`.
Final head: the commit that adds this note (code last changed in be9b59096).

## What leg 2 changed (ruling #11001: every start-up row +0, -6400 KiB kept)

- `refill` and `alloc_small` have the merge base's signatures again (`Option<()>`, no `align`).
- Spill hint: bit 63 of a class's partial-list head word (`SPILL_HINT`). `list` sets it on the two classes below
  when a class's partial list goes from empty to non-empty; `list`/`unlist` keep it; every reader masks with
  `LINK_MASK`. `refill`'s existing `K_PARTIAL != 0` test is the only test a class without partial slabs pays; with
  only the hint, refill returns `None`.
- `alloc_small_failed` (cold, `inline(never)`), in `alloc_slow`'s old `alloc_large` arm (size and align already live
  there): hint set -> `spill`; nothing -> clear the hint, retry `alloc_small`; then `alloc_large`. Behaviour change
  against `-2`: after a spill that finds nothing (align or `reuse_partial` refusal), the class spills again only once
  a class above lists a slab again (D-3.34 says so).
- `alloc_small` is `#[inline(always)]`: with two callers it stopped being inlined into `alloc_slow` (pair +57).
- D-3.34 and the cache-word comment describe the hint. Plants file updated (`no-hint` added; 8 plants;
  `spill-at-start-up` now forces the hint into `refill`'s test).

## Measured (keke, startup-pair against merge base 0fff1f95a, fixed layout)

| head | startup_instr_printf | c / setloc / wctype |
|---|---|---|
| 1065788ff (leg 1) | +115 | +0 |
| 71dba8cba (hint, alloc_small out of line) | +57 (job -startup3, rc 1) | +0 |
| be9b59096 (alloc_small inline) | job -startup4, pending | |

-startup3 also passed the release layout (WINDOW-BIN-BYTES not broken) and `hot_text_products` 44/44 on 71dba8cba.

## Pending at hand-back (keke, all on be9b59096's code)

- `heap-addrspace-recheck-3-startup4`: release so, startup-pair (bar printf +0), hot_text_products.
- `heap-addrspace-recheck-3-plants3`: the 8 plants, `--timeout 2400`, dir `/dev/shm/claude/HEAP-ADDRSPACE-RECHECK-3/plants-3`.
- `heap-addrspace-recheck-3-gate4`: `affected --run`; waits for -startup4 to end first (shared target/niji).
- `heap-addrspace-recheck-3-counts4`: #21 products test (refill/realloc VmSize) + cbench_malloc/startup vs base;
  waits for -gate4. Base tsvs: `~/work/HEAP-ADDRSPACE-RECHECK-2/base`, head: `~/work/HEAP-ADDRSPACE-RECHECK-3/head4`.

## Exact next step

Read the four logs. If -startup4 still shows printf WORSE: gdb tally (`~/work/HEAP-ADDRSPACE-RECHECK-3/steps.sh` +
`steps.py`) of the two `alloc_slow` calls, base vs head, per function; suspects: `refill`'s partial branch
codegen, `alloc_slow`'s fallback arm. Not measured: the cost per spilled malloc (no cbench row spills), and the
extra work in `list`/`unlist` on free-heavy rows (counts4 shows it).

SUPERSEDED: -lint0, -gate, -counts, -startup2, -plants, -plants2, -pair (leg 1, head 1065788ff); -startup3 (71dba8cba).
