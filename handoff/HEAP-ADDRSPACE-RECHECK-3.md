# HEAP-ADDRSPACE-RECHECK-3 (issue #21: the cross-class spill, D-3.34): handoff

Branch `task/heap-addrspace-recheck-3` (continues `-2` and `-1`; their handoffs hold the probe table, the accounting and
the spill's design; not redone). Code head 1065788ff (the spill as `-2` left it, gate in `refill` included; this run
changed no code). Build role keke `~/w/n4` (Zen 1). Scratch on keke: `~/work/HEAP-ADDRSPACE-RECHECK-3/`.

## Done (all on the code of 1065788ff)

- Step 0: clippy + static green (job heap-addrspace-recheck-3-lint0).
- The `-2` layout break is fixed by the gate: release products, WINDOW-BIN-BYTES ok, every mode at its window budget
  (float 1/1, fork 2/2, locale 2/2, tool 2/2, true 1/1, ...); `hot_text_products` 44/44 (job -startup2).
- Gate `affected --run`: 15 suites ok, 2706 passed, 0 failed, conformance 10/10 (job -gate).
- Plants file renamed to `handoff/HEAP-ADDRSPACE-RECHECK-3-plants.txt`; the no-spill patterns now match the `&& let`
  line, and a 7th plant (`spill-at-start-up`) forces the gate open and must break WINDOW-BIN-BYTES (release).
  First run (-plants) caught no-spill and no-spill-products, then stopped: the full-profile baseline build exceeded
  `--timeout 900`. Rerun with 2400 s (-plants2) caught both again; stopped by me at the refresh (the code it tests
  is to be redesigned, and it held the role busy). Both superseded: plants run again on the fixed head.

## Leg 2 (refresh) starts here

Role n4 holds the code of 1065788ff with release products (`target/niji`) and the pair's bench binaries
(`target/niji/bench/pair/{base,head}-pad0x0/cbench_startup`). No job of this story runs. Valid on 1065788ff but
NOT proof for a changed head: -lint0, -gate, -counts, -startup2 (rerun all on the fixed head, one at a time).

## Measured (keke, head vs the merge base 0fff1f95a)

| #21 step, VmSize KiB over start | base | head | glibc 2.39 |
|---|---|---|---|
| refill | 39236 | 32836 | 29568 |
| realloc | 41288 | 34888 | 28052 |

cbench_malloc, user instructions per op, base -> head (glibc): 9 rows equal (malloc_free_* 121.2, calloc_free_64
172.2, realloc_null_24 146.2, heap_mix_real 144.4); lifo_batch64 8215.3 -> 8216.4, realloc_grow_16step 5733.4 ->
5735.1, realloc_grow_x2 1727.6 -> 1727.8, calloc_free_4096 394.3 -> 394.5, realloc_within_usable 194.2 -> 194.3,
realloc_moving 425.5 -> 425.6 (base counts from `-2`'s run of the same base commit on this host; head job -counts).
ns medians (min-max, 5 rounds) are in the -counts log, e.g. malloc_free_16 24.84 (24.80-24.89) vs glibc 19.50.

**Start-up: WORSE.** `cargo xtask startup-pair --base ~/wl/src/0fff1f95a...` (job -pair, rc 1), ASLR off, fixed layout
(2 read-only PT_LOADs both sides): startup_instr_printf 60171 -> 60286 (+115, every round); startup_instr_c,
setloc, wctype +0; startup_kinstr_c -372 (noise). Randomised layout: +112.

## Cause of the +115 (gdb single-step of the printf child, base and head bench binaries of the pair)

The child calls `alloc_slow` twice (2 refills, 2 make_current, 2 collect, both sides); `spill` and `grow_in_place`
never run. Instructions per call: base 1422 + 751, head 1479 + 809 (= +115). By function: `refill` 733 -> 812
(+40 a call), `alloc_slow` (with `alloc_small` inlined) 260 -> 296 (+18 a call); everything else identical. The gate
test itself is 4 instructions a call (heap.rs:1772). The rest is the changed interface: `refill` now returns
`Option<Option<Block>>` (a 4-word return through memory) and carries `align` live across its calls, and `alloc_small`
unpacks it; refill grew 3602 -> 3916 B, alloc_slow 1335 -> 1489 B (fast layout bins).

## Exact next step (coordinator ruling on #11001: +115 not accepted; bar: every start-up row +0, -6400 KiB kept)

1. Make the spill pay nothing on the non-spilling refill. Two parts, both needed for +0:
   a. Interface: `refill` returns a register-sized value again, e.g. `Option<usize>`, 0 = "made current, retry",
      otherwise the spilled block's address tagged with `d - c` (1 or 2) in its low bits (blocks are 16-aligned);
      `alloc_small` builds the `Block` (usable `CLASSES[c + tag]`) in a cold arm. This removes most of the ~+50 a call.
   b. The gate test itself costs 4 instructions a refill (+8 on printf: still WORSE under startup-pair's rule), so the
      decision must leave refill's no-partial path entirely. Idea (unmeasured): fold it into the test refill already
      makes, `K_PARTIAL(c) != 0`: when a slab of class d is listed partial, mark classes d-1 and d-2 with a spill hint
      in a word that test reads, cleared when d's partial list empties; the branch taken on nonzero tells a real
      partial from a hint (cold). A program with no frees then runs refill byte-for-byte as on the base. `align`
      (spill only to a class whose size is a multiple of it) must then reach the cold branch without a new live value
      on the hot path; align <= 16 (every class qualifies) is the common case.
   Measure with `cargo xtask startup-pair --base ~/wl/src/<merge base>` (release products in the role; bar printf
   +0) before anything else, then the gdb tally (`~/work/HEAP-ADDRSPACE-RECHECK-3/steps.sh` + `steps.py` on keke:
   single-steps each `alloc_slow` call of the printf child, per function and per line) if it is not +0.
2. Then gate, plants (this file, `--timeout 2400`), counts, the release start-up check, one job at a time in the
   role (a gate started beside the start-up check rebuilt `target/niji` under it: job -startup, superseded).
3. Or a ruling (asked in the report): accept +115 user instructions in startup_instr_printf (+0.19%) for -6400 KiB
   refill/realloc VmSize on #21.

Not measured: the per-spilled-malloc cost (no cbench row spills).
