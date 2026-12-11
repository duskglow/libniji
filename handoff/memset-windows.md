# MEMSET-WINDOWS: per-class rep stosb bounds (leg 1: measurement done; leg 2: implementation)

Branch `task/memset-windows`. Code: `tools/probe/rep_window.{c,sh}`, `tools/probe/rep_window_table.py` (timing probe,
lab-only). Tables: `handoff/memset-windows/ivybridge.tab`, `handoff/memset-windows/skylakesp.tab` (columns: ns per call
with the rep string; vec/rep median of 11 interleaved rounds with its 10-90% range; def/rep = shipped default; below 1
is faster than the rep string). Hosts: kotori (Ivy Bridge, ERMS, no AVX2), mei (Skylake-SP, ERMS, AVX2, AVX-512F).

## Decision rule (coordinator #10601 accepted)
A bound changes only where the new choice is not slower at any placement, cache-hot (a0, a16, u7: the same buffer
every call) or cold (c16: the destination walks a 64 MiB region, larger than either class's last-level cache).

## Result so far (leg 1 of 2: measured, library unchanged; head = probe + tables)
* Skylake-SP memset (AVX2 fill vs rep stosb): cold, the AVX2 fill wins at EVERY size (0.55-0.67, 1 KiB-8 MiB). Hot: AVX2
  wins 1,024-2,560 (0.61-0.98, 10-90% below 1 at a0/a16/u7), rep wins 2,816-32,768 (1.05-2.2), AVX2 wins 36,864 B-1 MiB
  (0.44-0.76; u7 p90 1.06-1.13 at 36-64 KiB, the per-process bimodality also seen elsewhere), tie at 2 MiB, rep 1-5% at
  4-8 MiB (cold still AVX2 0.65). Under the rule: lower bound 1,280 -> 2,560; vector gap 36,864 up to 1,048,577.
* Skylake-SP memcpy (hot, mutually aligned, the window's placement): vector copy 0.62-0.94 up to 4,096, tie 4,608,
  rep movsb 1.05-1.53 from 5,120: window start 4,096 -> 4,608 (cold copy NOT measured yet: needed by the rule).

## Exact next step (leg 2)
1. cpu.rs: a `FillWindow { from, gap: (usize, usize) }` per class, chosen like `avx2_erms_window`:
   tunable t -> (t, no gap); ERMS + AVX2 + AVX-512F + no FSRM -> (2,560, (36,864, 1,048,577)); every other class
   (Ivy Bridge measured: no change; Haswell/Broadwell/FSRM unmeasured) -> (1,280, no gap). Store FILL_MIN and two new
   statics in `init_with` unconditionally; `force_erms` (selftest) installs the default window so tests stay
   host-independent; `publish_fill_erms_from` also writes two new asm words.
2. One predicate (systemic, not three copies): `cpu::fill_takes_erms(n, from, gap)`, used by `hot::bulk_fill`
   (new gap parameter; callers `fill_large`, `selftest::bulk_fill_kernel`) and `conv::fill`.
3. fold.S memset entry: after `cmpq fill_erms_from; jae`, test `n >= gap_from` (one fused cmp/jae on the rep
   path), then `n < gap_to` -> the vector path (`.Lset_out`'s NULL/AVX2 tests); words `niji_machine_fill_gap_from`
   (-1) and `_to` (0) in the padding of the `move_span` line (.data1); ffi.rs declarations with proof obligation
   (any value is a correct fill).
4. AVX2_ERMS_WIDE.0 4,096 -> 4,608 ONLY if a cold copy (add a c0 copy placement to rep_window.c: source and
   destination walk 64 MiB, mutually aligned) does not reverse it on Skylake-SP; tests `span(true, AVX2_ERMS_WIDE)`.
5. Tests: extend machine_scanners.rs bulk_kernel_choice (class table asserts like `erms_large_window`; bulk_fill at
   2,559/2,560/36,863/36,864/1,048,576/1,048,577 with the window passed in); plants: from `>` for `>=`, gap end
   `<=`, gap test dropped in fold.S, class without the AVX-512F test.
6. D-4.14 amendment row (MEMSET-WINDOWS), release note, then gate + plants on sh4, and one booked verification on mei
   and kotori running `bin_base` and `bin_new` together (rep_window.sh takes several binaries): def column of new must
   match the faster kernel per row, and Ivy Bridge new == base.

* Ivy Bridge memset: hot, the SSE2 fill beats `rep stosb` by 3-13% at 1,024-3,840 B and 3-6% at 34-262 KiB (these are
  the MEMCPY-CLASS-TABLE leads). Cold, `rep stosb` wins: SSE2/rep 1.105 at 1,280, 1.33 at 2,048, 1.56 at 3,584, 1.62 at
  4 KiB, about 2.0 from 32 KiB to 8 MiB (10-90% range above 1 on every row). Raising FILL_ERMS_MIN or adding a vector
  gap fails the rule. FILL_ERMS_MIN 1,280 stays. Note that 1,024 cold is 0.93 (SSE2 wins), so the crossover lies between 1,024 and 1,280.
* Ivy Bridge memcpy (hot, mutually aligned): vector copy wins up to 4 KiB (0.84-0.91), `rep movsb` 2-4% faster from
  4,608 B (shipped start 6,144). Not acted on: outside this brief, hot only, and D-4.14 found losses at other placements.

## Open questions / next
* What could justify a hot-only window: a memset size AND hotness mix of real programs (no such kit exists; the
  `wl_percall` memset spec is per-call counts at fixed sizes). Only if a workload asks for it (coordinator #10601).
* FSRM P-cores and N100: not measured (owe #447; N100's name does not resolve from chisato).
* nico: ssh host-key verification failed from chisato (not worked around).

## What not to redo
The cache-hot-only sweep: on Ivy Bridge both its leads reverse with a cold destination; on Skylake-SP cold agrees with the vector fill. Do not re-sweep Ivy Bridge memset.
