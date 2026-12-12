# HEAP-ADDRSPACE-RECHECK-5 (issue #21: the cross-class spill, D-3.34): handoff

Branch `task/heap-addrspace-recheck-5` (continues `-4`, `-3`, `-2`, `-1`; their handoffs hold the probe table, the
spill's design and the hint). Build role keke `~/w/n1` (Zen 1). Scratch on keke: `~/work/HEAP-ADDRSPACE-RECHECK-5/`.
Jobs ran on 7163d29d1; later commits change only handoff/.

## What this leg did (owner's 12-11 scope: merge, narrow, measure; the invariant is not fixed here)

1. Merged origin/next 3a05e4b2b. The heap.rs conflict was alloc_slow's fallback: the spill keeps
   `alloc_small_failed`, whose last resort now calls `alloc_large` with a mode (`with_mode!`), as next does. The
   spill test's calls take the allocation token. The products tests moved to `niji-products` (`--test image`).
2. Narrowed D-3.34, the `spill` doc comment, the `SPILL_HINT` doc and the test comment to what the code keeps:
   `spill` looks at a class's current slab, its list head and (through `reuse_partial`, which weighs only the
   head) the slab after it. **Known limit (recorded in D-3.34):** class `d` above lists [X, Z] with current slab
   Y, X listed by `reuse_partial` with nothing written free, Y with words to open and nothing written free, Z
   with a word or more of freed blocks: `reuse_partial(Y)` declines on X, Z is never examined, the hint of `c`
   is cleared and set again only when a class above goes from no partial slab to one. The same head-only test
   limits a class's own reuse. Cause: a slab with nothing written free at a list head. -4's handoff line "Two
   passes always suffice" is wrong for that state.
3. Measured (below).

## Measured (keke, Zen 1; head 7163d29d1 vs next 3a05e4b2b)

- One spilled malloc (scratch probe `~/work/HEAP-ADDRSPACE-RECHECK-5/probe/spillprobe.c`, static build as
  cargo xtask bench builds, user-space instructions per call over batches of 32, 41 rounds after 3 warm):
  class 1792 in steady spill into class 2048's freed blocks: **655.06** median (min 655.06, max 655.09); the same
  program on next (1792 on its own slab's fast path): 71.06 (min = max). **9.2x per spilled malloc.** glibc 2.39
  on the same program: 459.88. free: 67.06 on both (glibc 207.25). On the head the probe's `own1792` mode spills
  too (class 2048's freed blocks set the hint first), so next's row is the unspilled comparison.
- cbench_malloc niji instr/call: every row +0.0 except realloc_grow_x2 1727.4 -> 1727.5 and
  realloc_grow_16step 5734.0 -> 5733.6; glibc's column moved by up to 1.2 between the runs (same binary): noise.
- Start-up pair (release products, fixed layout, judged): instr_c 2090 +0, printf 60278 -> 60272 (-6), setloc
  +0, wctype +0, kinstr_c (user+kernel) median +31 with overlapping spreads (base 146206..146838, head
  146437..146834), verdict ok. hot_text_products 45/45.
- #21 (heap_meta_products, Zen 1): malloc1 4420, alloc 28996, refill 31044 (bound 31044; first spill 32836),
  realloc 33096 (bound 33096; first spill 34888) KiB over start. The bounds set on Skylake-SP hold on Zen 1 at
  the same level.

## Tests and plants

No new test (no behaviour change). Plants file `handoff/HEAP-ADDRSPACE-RECHECK-5-plants.txt`: -4's 10 plants,
re-run on the merged head (next's token change touched the same functions); the products plants name the new
target, `no-partial-gate`'s message is `3584 B` (the check that catches it). More than 8: the inherited set.

## Jobs (keke)

Final: heap-addrspace-recheck-5-gate2 (rc 0), -plants3, -counts2 (rc 0), -base1 (rc 0, next in a RAM copy).
SUPERSEDED: -gate1 (killed while queued: the role lacked the plants commit), -plants1 (same), -counts1 (same),
-plants2 (baseline timed out at 600 s: the full-profile `cargo xtask so` on loaded keke; rerun at 1800 s).

## Exact next step

Land it (owner's rule met: no bench or start-up row worse, refill/realloc keep their gain). Follow-up story:
keep the spill reuse by what the lists hold (no slab with nothing written free at a list head, or the hint kept
while a class above lists a slab with written free blocks), with the D-3.34 state as the test and the two-pass
stop as the plant; and the 9.2x per spilled malloc (each spill runs the whole slow path while `c` has no slab).
