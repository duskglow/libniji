# STARTUP-PAIR-DETERMINISTIC (handoff): start-up counts judged at a fixed address layout

Branch `task/startup-pair-deterministic` (base next 9b818d928). Role keke:~/w/n3 (AMD EPYC 7551, the CPU of CI's
`cbench_startup` instruction limits). Decision D-X.228. Premise: STATIC-MALLOC-REALLOC-KEY-2 (flag #10359, ruling #10399).

## The change
* `bench/c/cbench_startup.c`: each counted child (instr_row) sets ADDR_NO_RANDOMIZE in its persona before its exec
  and checks that it took (`child_layout`); `CBENCH_STARTUP_ASLR=1` clears it instead (so even a parent under
  `setarch -R` counts randomised). A child whose layout cannot be set as asked exits 6 and the run fails with a
  message naming the knob. Uncounted (timing) rows are unchanged. Test hook: `CBENCH_STARTUP_CHILD=fixed-layout` or
  `random-layout` makes every counted child check its own persona (modes after every counted mode in main).
* `xtask/src/startpair.rs`: `counted_env` sets CBENCH_COUNTERS, CBENCH_ROWS and CBENCH_STARTUP_ASLR (always, so an
  inherited value never decides); the judged pairs (unpadded, padded on a flip) are fixed; one randomised unpadded
  pair is printed after them, "reported, never judged". The judge rule is unchanged (head median above base max):
  at a fixed layout that is exact, any +1 is WORSE, equal code is +0.
* `cargo xtask bench` and CI's instr limits read the same fixed counts (the setting lives in the program).

## Other judged counts (brief step 2): already fixed, nothing to change
* `hot_text_products` (instruction ratio and every fault bound): `no_randomisation()` before each counted spawn.
* `heap_meta_products`: `with_fixed_layout`. wl_count / wl_stats / wl_run: `setarch -R` (D-X.151).
* every cbench program including `cbench_counters.h` (hot, memref, opt, locale, malloc, stdio, patterns, libm,
  netdb, fstree, time, unmeasured...): `ctr_fixed_layout` re-execs with ADDR_NO_RANDOMIZE when counted. Without the
  header: aio, nscache, services, thread (no counters at all) and cbench_startup (this change).
* crates/boundary counting tests, randomised but safe by design: heap_foreign_pair_cost (differenced MANY-FEW loop of
  malloc(64)/free, no copy kernel on the path; bound +2%), placement_sweep (operands placed in its own pages; bounds are
  percent ratios with ~10% headroom), setlocale_posix_repeat / setlocale_env_repeat (relative: POSIX vs C, +25% and
  per-call slack), libm_fma_select / exp_quick (relative, margins of CALLS or 400 per call). None judges an absolute
  count at a 1-instruction margin. Not changed; a future tight absolute bound there should fix the layout first.

## Evidence (keke, jobs startup-pair-deterministic-counts / -gate / -plants / -plus7 / -plus7b; rerun on the final head as -gate2/-plants2/-counts2 (same numbers) and, after the decision moved to the reserved D-X.228 record, -gate3/-plants3/-counts3 (counts = counts.sh then plus7.sh), the jobs named for the hand-back)
* Same program, 11 rounds, fixed (startup-pair --base n3, head n3): one value per user row, base and head alike:
  c 2213, setloc 54361, printf 59273, wctype 54841 (min = median = max). kinstr (user+kernel) still spreads
  146157..147602 (kernel work; judged with KERNEL_SLACK as before).
* Same run, randomised (reported): setloc 54344..54368, printf 59248..59280, wctype 54824..54849; medians -1/-1/+0 on
  equal code. The fixed value is one point of that range (setloc 54361), not its minimum.
* `bench --compare --counters cbench_startup` (fixed): c 2109, setloc 55637, printf 60307, wctype 56117; all under
  the EPYC limits (2237, 69800, 73600, 70900); rc 0.
* +7 nops after `_start`'s endbr64 (static crt), head vs clean base: see "Plus7" below.
* Gate (direct tier): clippy 0, static 0, affected --list 0, affected --run 0.
* Plants: 5 of 5 CAUGHT (handoff/STARTUP-PAIR-DETERMINISTIC-plants.txt). Not planted: the judged `measure(.., false)`
  in `run` (no unit seam; the 11-round run above shows the judged pair fixed).

## Plus7
Job startup-pair-deterministic-plus7b (7 nops after `_start`'s endbr64 in csys/src/machine/entry.S, a copy of the tree
built cold; base: the clean n3 products, rebuilt first). Fixed, judged: c 2213 -> 2220, printf 59273 -> 59280, setloc
54361 -> 54368, wctype 54841 -> 54848: +7 exactly, min = median = max on both sides, all 4 WORSE, exit 1. Randomised,
reported: +7, +7, +12, +7 by median (same sign), but the old judge would have passed printf, setloc and wctype (head
median under the base's randomised max). Job -plus7 (first try) is void: the copy's `target` is a symlink to n3's
ram target, so the planted build replaced n3's products; both sides read 2220 (fixed +0, the randomised pair +6/+5 on
that equal code). n3's products were rebuilt clean in -plus7b before its pair (base 2213 again).

## Notes
* The first gate after landing compares a base whose cbench_startup.c still randomises against this head: a
  base-randomised vs head-fixed pair can read a few instructions either way once; from then on both sides are fixed.
* A host whose seccomp refuses personality(ADDR_NO_RANDOMIZE) now fails the counted run instead of counting noise;
  `CBENCH_STARTUP_ASLR=1` is the escape (hot_text_products already panics there).

## Exact next step
None. Not to redo: the survey above, the plants.
