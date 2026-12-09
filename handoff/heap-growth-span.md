# HEAP-GROWTH-SPAN (2026-12-09): measured first, design G not built

Branch `task/heap-growth-span` (stacked on `task/heap-growth-in-place-2`, head code 583d4784a; this story adds no
code), role keke:~/w/n4 (Zen 1). Record: `records/saturation/SR-90.toml`.

## Decision rule (stated before the result)
Build G only if, in some kit workload that is behind stock, removing mid-size growth moves cuts faults by >= 1% of the
row or >= 10 per program run (or copies materially); otherwise hand back the numbers and stop.

## Method (black box, no allocator source)
* Counter: an `LD_PRELOAD` shim interposing the malloc family (pass-through) that counts `realloc` calls, growth, moves
  (pointer changed) and bytes copied by old usable size band. Same glibc-kit binaries for both sides; libniji through
  its `ld.so --library-path` (dynamic, so each row carries libniji's ~+50 faults per process start-up baseline).
  With the whole family replaced, libniji routes its own allocations through it (D-X.156), so its internal reallocs count.
* All 30 kit workloads plus six buffer-growing programs: bash `read` of one 1 MiB line and of 3000 lines of 100 to
  9100 B, gcc's cc1 on a preprocessed file, `sort -u`, gawk and sed concatenating long lines.
* Upper bound for G: a scratch build (never committed) where a block grown past 2 KiB (to <= 64 KiB) moves once to a
  64 KiB block that then keeps it (`move_target` + `keeps_in_place`), pages touched only as written, as G's span
  would be. Compared with an unpatched build made the same way (`cargo xtask so`, fast profile), back to back.

## Results (keke; faults per `perf stat`, cycles:u+k in M)
| row | stock | libniji A | upper bound B | B-A | mid-size moves A -> B |
|---|---|---|---|---|---|
| tar-c (-r 10, 3 alternations) | 411 (-r 3) | 425 / 425 / 428 | 422 / 422 / 422 | -3 to -6 (0.9%) | 17 -> 0 |
| tar-gz | 534 | 574 to 693 | 590 to 683 | noise (+-60) | 17 -> 0 |
| make -n | 9403 | 7417 | 7385 | -32 (0.4%) | 5 -> 0 |
| du, ls-lR, ls-l-enUS (no mid-size growth) | 3361 / 3152 / 3133 | 4148 / 3823 / 4028 | 4142 / 3843 / 4053 | -6 / +20 / +25 (layout) | 0 / 1 / 1 per run |
| bash 3000 lines | 174 | 275 | 280 | +5 | 2175 -> 2175 (one move per line > 2 KiB, G's own move) |
| cc1, sed-long, gawk-long | 1895 / 6243 / 15485 | 1995 / 6297 / 15551 | 2003 / 6304 / 15534 | +8 / +7 / -17 | 5 / 6 / 5 -> 5 / 1 / 3 |
| probe grow +256 B to 256 KiB | 104, 2 moves | 129, 12 moves | 115, 10 moves | -14 | |
| probe grow x1.25 to 200 KB | 97, 2 moves | 124, 12 moves | 110, 10 moves | -14 | |
cycles:u+k: tar-c A 594, B 530 in one run, but the same build pair spans 523 to 689 M cycles:k across repeats: no
measurable time effect. Every other kit row has no mid-size growth move at all (sort, wc, seq, printf-loop, sed-s
(1.7 M moves, all < 1 KiB), grep, gzip, md5sum, ...). Full tables: keke:~/tmp/hgs/out/ (count-*.txt, perf-*.txt,
extra-*.txt, grow-*.txt) and the job logs.

## Verdict
Below the rule: G is not built; `forecast_mid` and its slack stay. The growth span's best case is 0.9% of tar-c's faults
and 0.4% of make -n (already 0.79x stock). Also: with a 2 KiB threshold G cannot meet its own acceptance (grow +256 B at stock's 2 moves): the
upper bound still makes 10 moves, all below 2 KiB (x2 forecast to 1 KiB, exact classes 1 to 2 KiB) or large-block remaps.
The tar-c/du/ls fault gaps to stock are elsewhere (start-up baseline, per-class pages: HEAP-CLASSES-1K-4K, design M).

## Open questions / not to redo
* Ruling asked: accept "G not built" for D1 (owner adopted G as this story, measure first).
* Not measured: a lower threshold (1 KiB) for the move-once rule. tar-c makes 46 moves of 1 to 2 KiB blocks (stock 1)
  and 577 below 1 KiB (stock 471); their copies are about 70 KiB per run, so the same bound likely applies.
* Do not redo the shim with only `realloc` interposed: libniji's internal allocations then bypass it.
* `pgrep -f <script>` over ssh matches its own command line (a waiter that never ends).

## Next step
None for G. If the owner wants the 1 to 2 KiB band checked, rebuild the scratch upper bound with the threshold at 1 KiB
(the two `SCRATCH` edits in this note's method) and rerun keke:~/tmp/hgs/ab2.sh.
