# HEAP-ADDRSPACE-RECHECK-4 (issue #21: the cross-class spill, D-3.34): handoff

Branch `task/heap-addrspace-recheck-4` (continues `-3`, `-2`, `-1`; their handoffs hold the probe table, the
accounting, the spill's design and the hint's interface; not redone). Build role mei `~/w/s2` (Skylake-SP).
Scratch on mei: `~/work/HEAP-ADDRSPACE-RECHECK-4/`. Code last changed in 0630728be.

## Why the hint version reused less (cause, fixed)

`spill` made a class's listed slab current and took a block from it. That slab can be one `reuse_partial`
listed: an old current slab, full up to its frontier, with words still to open and nothing written free.
`take_current` then found nothing. When both classes above were in that state on one call, `spill` returned
`None`, `alloc_small_failed` cleared the hint, and nothing set it again for the rest of #21's refill step (no
more frees, so no class above went from an empty partial list to a listed one). Every later refill took a new
slab. Leg 1 had the same one-pass `spill` but tried it at every refill, so it recovered on the next call.
Fix: a second pass over the same class (`for _ in 0..2`). The slab just made current now has words to open, so
`reuse_partial` switches it for the class's next partial slab. `spill` returns `None` only when neither class
above has a written free block on its terms. Two passes always suffice: only `reuse_partial` lists a slab with
nothing written free, and such a slab always has words to open.

## Measured (mei, Skylake-SP)

| | hint (be9b59096, keke) | this head | leg 1 bound | glibc |
|---|---|---|---|---|
| #21 refill VmSize over start | 35140 | 31044 | 32836 | 29568 |
| #21 realloc | | 33096 | 34888 | 28052 |
| need under RLIMIT_AS | | 33096 | 34888 | 29568 |

Bounds tightened to this head's level (refill 31044, realloc 33096, AS_HEADROOM 33104).
The code is the same as the final head's (0630728be; later commits change only tests, plants and handoff). On mei:
- startup pair against merge base 0fff1f95a (ASLR off): startup_instr_c 2110 +0, printf 60024 -> 60018 (-6),
  setloc 55355 +0, wctype 55834 +0 (job heap-addrspace-recheck-4-counts1; hot_text_products 44/44 on the
  release products).
- cbench_malloc niji instr/call, base (job -base1, merge base built in a RAM copy) vs head (-counts1): every row
  +0.0 except lifo_batch64 8211.1 -> 8211.4 and realloc_grow_16step 5732.8 -> 5733.0. Between the two runs the
  glibc column moved by up to 0.4 on the same glibc binary, so both are within the counters' noise. Not
  measured: the cost of one spilled malloc (no cbench row spills).

Both bars hold on this one head: ruling #11001's (printf +0) and #21's (refill <= 32836).

## Tests and plants

`freed_blocks_are_reused_before_a_new_slab` gains the state: class 2048, the slab `reuse_partial` listed ahead
of a partial slab with 64 freed blocks; `malloc(1792)` must get one of the freed blocks. Plants file
`handoff/HEAP-ADDRSPACE-RECHECK-4-plants.txt` has 10 plants: leg 3's 8, plus `one-pass` (rt test) and
`one-pass-products`, which proves the tightened #21 bound catches this regression. The `spill-at-start-up`
plant's replacement had ` | ` in it, the file's field separator (its baseline failed); it now uses `^`.

## Exact next step

Nothing left for this story: land it. If a Zen 1 host ever disagrees with the tightened bounds, measure there
before changing them (the alloc level, 28996, is the same on both hosts). Not done: the MOVE_STEPS (node-change)
bounds were measured before D-3.34 and stay loose (refill 31044..35396 here, bounds 39236..43588); tightening
them is a separate change.

A test gap is closed here. With the hint, the existing 3584 and 7168 checks never reached `spill` (only the
two classes below a listing class hold the hint), so the `three-up` plant survived (plants2). The test now
gives 3584 the hint through class 5120. The 7168 check (class 8192 has no partial slab) still does not reach
`spill`. In the final run the 3584 check catches `no-partial-gate` (3584 now spills, and under the plant it takes
a block from a class with only a current slab). That is a real catch, but the plants file's message regex still
names the 5120 check, so plants3 reports WARN-NO-MSG. If the file is rerun, set that plant's msg to
`msg:3584 B`.

## Jobs (mei)

Final: heap-addrspace-recheck-4-gate2 (rc 0) and heap-addrspace-recheck-4-plants3 (9 CAUGHT, 1 WARN-NO-MSG,
0 SURVIVED) on f9d9c25de. Counts: -counts1 and -base1, on code identical to the final head. SUPERSEDED: -probe1
(first measurement), -plants (the plants file's ` | ` defect), -plants2 (three-up survived), -gate1 (before the
test change).
