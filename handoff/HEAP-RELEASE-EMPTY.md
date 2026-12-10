# HEAP-RELEASE-EMPTY: return empty slabs to the kernel automatically (design R, D-3.33)

Branch `task/heap-release-empty`, base origin/next 33afa152e. Code head 245249cf7 (the jobs below ran on it); the
commit after it adds only this note, the plants results and the report.

## What changed

- `release_slab` (crates/rt/src/heap.rs): after pushing an emptied slab on its shard's LIFO list, if the shard then
  holds more than the kept count, `discard_past` (cold, out of line) walks `keep` links and discards the slab at that
  position (`Pages::discard` = `MADV_DONTNEED`) unless it is `DISCARDED` already, and marks it. Invariant: every slab
  at position >= keep is discarded, so one discard per release is enough and `trim` skips them. `take_held` pops the
  resident ones first. Nothing on the malloc/free fast paths.
- Kept count: `KEEP_EMPTY` = 4 (owner D2), max 256; `Heap::set_keep_empty`; the heap stays all-zero (field stores
  count+1). Tunable `niji.malloc.keep_empty_slabs` (0..256, no glibc alias, not in secure mode), read at start-up in
  both `runtime::start` instances (one getenv shared with perturb), listed by `ld.so --list-tunables`.
- Tests: heap_and_sync `emptied_slabs_past_the_kept_count_give_their_pages_back` (discard count per release, trim
  skips discarded, reuse then discard again, keep 0 / 2 / above max); config `keep_empty_slabs`; ldso_program_options
  `--list-tunables` lines. Docs: docs/tunables.md row, release note, record D-3.33.

## Threshold sweep (keke, Zen 1, host load 30-50; jobs heap-release-empty-sweep2, counts3)

Rule stated first (brief): keep 4 unless another value is no worse on every kit row and better on resident size or
faults. Probe = the design analysis' hp.c plus a `cycles` mode (R peaks, each all freed: the re-fault cost of a small
threshold), dynamic, through each build's ld.so; kit rows = the wl kit (`-release-dyn`) binaries,
`env -i` pinned environment, `setarch -R`. perf stat -r 5 (instructions:u, page-faults, cycles:u + cycles:k),
`strace -f -c` for madvise calls, probe deltas (faults, VmRSS left after the measured part, KiB). Cycles are under
host load: treat differences under ~10% as noise; faults and instructions are deterministic.

| row | metric | glibc | base | T=0 | T=1 | T=2 | T=4 | T=8 | T=16 |
|---|---|---|---|---|---|---|---|---|---|
| hp freeall 3000 8388608 | instr:u M | 2.2 | 2.2 | 2.2 | 2.2 | 2.2 | 2.2 | 2.2 | 2.2 |
| | faults | 2247 | 2316 | 2319 | 2318 | 2318 | 2318 | 2318 | 2318 |
| | cycles u+k M | 20.0 | 20.1 | 21.4 | 20.5 | 22.1 | 21.2 | 20.3 | 23.1 |
| | madvise | 0 | 0 | 32 | 31 | 30 | 28 | 24 | 16 |
| | probe faults / rss KiB | 2063 / 276 | 2123 / 8832 | 2123 / 696 | 2123 / 952 | 2123 / 1208 | 2123 / 1720 | 2123 / 2744 | 2123 / 4792 |
| hp freeall 64 8388608 | instr:u M | 48.6 | 43.2 | 43.2 | 43.2 | 43.2 | 43.2 | 43.2 | 43.2 |
| | faults | 3005 | 2516 | 2519 | 2518 | 2518 | 2518 | 2518 | 2518 |
| | cycles u+k M | 38.9 | 30.7 | 35.8 | 33.8 | 36.3 | 31.5 | 34.4 | 34.5 |
| | madvise | 0 | 0 | 31 | 30 | 29 | 27 | 23 | 15 |
| | probe faults / rss KiB | 2821 / 11392 | 2321 / 9620 | 2321 / 1672 | 2321 / 1928 | 2321 / 2184 | 2321 / 2696 | 2321 / 3720 | 2321 / 5768 |
| hp churn 100000 1000000 200 | instr:u M | 247.8 | 379.4 | 379.4 | 379.4 | 379.4 | 379.4 | 379.4 | 379.4 |
| | faults | 3642 | 3934 | 3936 | 3936 | 3936 | 3936 | 3936 | 3936 |
| | cycles u+k M | 645.8 | 506.8 | 463.8 | 469.3 | 467.8 | 445.0 | 459.6 | 528.7 |
| | madvise | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| | probe faults / rss KiB | 3262 / 13156 | 3541 / 14504 | 3541 / 14492 | 3541 / 14492 | 3541 / 14492 | 3541 / 14492 | 3541 / 14492 | 3541 / 14492 |
| hp churn 20000 200000 4000 | instr:u M | 130.1 | 162.9 | 162.9 | 162.9 | 162.9 | 162.9 | 162.9 | 162.9 |
| | faults | 10589 | 11971 | 12015 | 11973 | 11973 | 11973 | 11973 | 11973 |
| | cycles u+k M | 561.7 | 432.1 | 446.6 | 366.6 | 418.5 | 400.7 | 420.7 | 447.6 |
| | madvise | 0 | 0 | 4 | 2 | 1 | 0 | 0 | 0 |
| | probe faults / rss KiB | 10366 / 41572 | 11735 / 47280 | 11776 / 46408 | 11735 / 46756 | 11735 / 47012 | 11735 / 47268 | 11735 / 47268 | 11735 / 47268 |
| hp cycles 3000 8388608 20 | instr:u M | 33.6 | 31.2 | 31.2 | 31.3 | 31.3 | 31.3 | 31.3 | 31.4 |
| | faults | 40646 | 2323 | 41231 | 40014 | 38798 | 36366 | 31502 | 21774 |
| | cycles u+k M | 266.2 | 64.2 | 266.6 | 269.0 | 259.0 | 239.0 | 220.7 | 172.7 |
| | madvise | 0 | 0 | 640 | 620 | 600 | 560 | 480 | 320 |
| | probe faults / rss KiB | 40462 / 276 | 2130 / 8860 | 41035 / 696 | 39819 / 952 | 38603 / 1208 | 36171 / 1720 | 31307 / 2744 | 21579 / 4792 |
| hp cycles 300 4194304 20 | instr:u M | 131.7 | 104.6 | 104.7 | 104.7 | 104.7 | 104.7 | 104.7 | 104.6 |
| | faults | 21448 | 1387 | 22003 | 20786 | 19570 | 17138 | 12274 | 2546 |
| | cycles u+k M | 165.4 | 63.4 | 164.8 | 154.0 | 154.8 | 136.7 | 107.5 | 63.2 |
| | madvise | 0 | 0 | 340 | 320 | 300 | 260 | 180 | 20 |
| | probe faults / rss KiB | 21264 / 364 | 1192 / 5044 | 21805 / 456 | 20589 / 712 | 19373 / 968 | 16941 / 1480 | 12077 / 2504 | 2349 / 4552 |
| ls-l-enUS | instr:u M |  | 1213.1 | 1214.0 | 1214.0 | 1214.0 | 1214.0 | 1214.0 | 1214.0 |
| | faults |  | 3751 | 3741 | 3741 | 3741 | 3741 | 3741 | 3741 |
| | cycles u+k M |  | 2296.4 | 2424.6 | 2286.0 | 2269.0 | 2252.8 | 2319.1 | 2255.0 |
| | madvise |  | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| ls-lR | instr:u M |  | 1115.8 | 1116.6 | 1116.6 | 1116.6 | 1116.6 | 1116.6 | 1116.6 |
| | faults |  | 3541 | 3531 | 3531 | 3531 | 3531 | 3531 | 3531 |
| | cycles u+k M |  | 2344.4 | 2234.0 | 2270.3 | 2290.2 | 2237.6 | 2193.6 | 2287.4 |
| | madvise |  | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| du | instr:u M |  | 112.2 | 112.3 | 112.3 | 112.3 | 112.3 | 112.3 | 112.3 |
| | faults |  | 4171 | 4661 | 4181 | 4171 | 4171 | 4171 | 4171 |
| | cycles u+k M |  | 1028.5 | 1012.4 | 999.0 | 983.6 | 935.6 | 1071.2 | 1070.1 |
| | madvise |  | 0 | 40 | 20 | 10 | 0 | 0 | 0 |
| sed-s | instr:u M |  | 9934.6 | 9934.6 | 9934.6 | 9934.6 | 9934.6 | 9934.6 | 9934.6 |
| | faults |  | 330 | 330 | 330 | 330 | 330 | 330 | 330 |
| | cycles u+k M |  | 4050.5 | 3960.6 | 3818.8 | 3918.7 | 3880.4 | 3889.4 | 3941.1 |
| | madvise |  | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| tar-c | instr:u M |  | 60.9 | 60.9 | 60.9 | 61.0 | 61.0 | 61.0 | 61.0 |
| | faults |  | 533 | 534 | 534 | 534 | 534 | 534 | 534 |
| | cycles u+k M |  | 546.8 | 520.5 | 501.4 | 595.9 | 523.4 | 666.2 | 693.7 |
| | madvise |  | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| sort-C | instr:u M |  | 1501.8 | 1501.8 | 1501.8 | 1501.8 | 1501.8 | 1501.8 | 1501.8 |
| | faults |  | 33715 | 33715 | 33716 | 33715 | 33716 | 33715 | 33715 |
| | cycles u+k M |  | 2536.3 | 2138.5 | 2410.4 | 2387.3 | 2328.3 | 2451.6 | 2729.4 |
| | madvise |  | 0 | 0 | 0 | 0 | 0 | 0 | 0 |

### Reading the sweep

- **freeall 3000 (8 MiB freed): resident left 8832 KiB (base) -> 1720 KiB at T=4** (696 at T=0; stock 276). The
  floor at T=0 (696 KiB) is the thread's current slab and metadata, not empty slabs; each kept slab adds 256 KiB.
  So "near stock's" is NOT met at the owner's 4: 1.7 MiB against 0.27 MiB (RULING below).
- **Too small re-faults:** repeated peaks (`cycles`): T=0 41231 faults (stock 40646, base 2323), T=4 36366, T=16
  21774; cycles u+k T=4 239M against stock 266M, so at 4 we still fault less than stock and stay ahead in cycles. du
  (kit): T=0 +490 faults and 40 madvise calls over 10 runs, T=1 +10, T>=2 equal to base. churn 20000: T=0..2 make 4/2/1
  madvise calls and T=0 +44 faults; T>=4 none.
- **Kit rows at T=4 against base:** faults ls-l-enUS 3741 (3751), ls-lR 3531 (3541), du 4171 (4171), sed-s 330 (330),
  tar-c 534 (533, inside its run spread), sort-C 33716 (33715); instructions:u equal within 0.07%.
- **Decision:** no value is better than 4 without being worse elsewhere: T<=2 lowers resident size but re-faults more
  (cycles rows; T=0 also du), T>=8 re-faults less but keeps more resident. Read as "no worse anywhere, better
  somewhere", the rule keeps 4. Read literally, both 2 and 8 pass it (no kit row worse, each better on one of
  resident size or faults) in opposite directions, so it cannot choose between them; 4 stays, the owner's value.

## Official counts (heap-release-empty-counts3, wl_count, static env pin, lowest of 5; new 245249cf7 vs base 33afa152e)

| row | new faults | base | glibc | new/base | new instr:u / base |
|---|---|---|---|---|---|
| ls-l-enUS | 3672 | 3682 | 3112 | 0.9973 | 1.0000 |
| ls-lR | 3462 | 3472 | 3132 | 0.9971 | 1.0000 |
| du | 4092 | 4102 | 3332 | 0.9976 | 1.0000 |
| tar-c | 464 | 464 | 401 | 1.0000 | 1.0001 |
| sed-s | 260 | 261 | 212 | 0.9962 | 1.0000 |
| sort-C | 33641 | 33641 | 33595 | 1.0000 | 1.0000 |

wl_verdict FAIL on du (4092 = 1.228x glibc over its held level 1.1891): base is over it too (4102); this change
lowers it. INFORMATIONAL, not this story's.

## cbench_malloc (heap-release-empty-percall, keke, instructions per call, niji / glibc)

malloc_free_* 121.2 / 147.2 (0.824), lifo_batch64 8214.2 / 11348.6, realloc_grow_x2 1749.6 / 2073.4,
realloc_grow_16step 5700.3 / 10860.8, calloc_free_64 172.2 / 283.2, calloc_free_4096 425.3 / 630.4,
realloc_within_usable 193.2 / 195.2, realloc_moving 424.5 / 746.9, realloc_null_24 145.2 / 174.2, heap_mix_real
144.4 / 201.5. Every row stays ahead of stock. Against LS-HEAP-FOOTPRINT's percall (mei, another host, so a cross-host
comparison only): malloc_free 121.1 -> 121.2, lifo_batch64 8210.7 -> 8214.2, heap_mix_real 143.8 -> 144.4, all
within 0.5% (the 5% condition). No same-host base run was made (a percall job is ~75 min here).

## Jobs (keke, role r3, final code 245249cf7)

heap-release-empty-gate2 GREEN (11162 passed, conformance 33/33), heap-release-empty-plants2 5/5 CAUGHT,
heap-release-empty-precheck2 GREEN, heap-release-empty-counts3 (table above), heap-release-empty-percall,
heap-release-empty-fullprof (NIJI_FULL_PROFILE so + hot_text_products: 40 passed), heap-release-empty-sweep2
(evidence; ~/work/HEAP-RELEASE-EMPTY/sweep.tsv, hp.c, sweep.sh on keke).
Superseded: heap-release-empty-unit (early unit run), -precheck (red: a shadowed `tunables` binding in the second
`runtime::start`, and the decision row written into the train-owned plan file; both fixed), -counts and -counts2
(killed while queued / `Permission denied` on the script's mode: run with `bash` now), -gate and -plants (killed:
started on the red tree), -sweep (kit path lookup; fixed in sweep2).
Not run: `cargo xtask test` (the FULL run is the train's, owner 11-19); layout-bins diff not made (§9): the new code is
one cold out-of-line function plus a compare in `release_slab` (runs only when a slab empties) and a few bytes in
`runtime::start` (an Option test; the parser is cold, inline(never)); fullprof hot_text_products green.

## Decisions in force

D-3.33 (record). Kept count 4: confirmed by ruling #9684 (keep the owner's 4; no count is better on every row;
the residual against stock waits for the design series' full measurement, state/POST-SERIES.md).

## Open

- The remaining 696 KiB floor (the current slab of each class stays with the thread's cache) is not empty-slab
  release; a later story could discard the free pages of an idle cache's current slab.

## HEAP-RELEASE-EMPTY-2 (continuation, branch task/heap-release-empty-2, no code change)

The CI red on c5f9de361 (mei, ci-gate-c2968ae7d, `fstree_products fstree_equals_the_reference`) is on the
reference side. The host-glibc probe's `stat` of `rp/ch/l35` (36 links) answered ELOOP on the first try and on all
3 retries, while l0..l34 resolved. The test itself calls this "a fault in this run, not a difference". libniji code
cannot reach a glibc-linked binary's `stat` system call. The same fault hit an earlier mei CI run of another branch
(ci-gate-a3dfe5b3b, 12-08, stopping at l20). It recurs on the CI host (this run peaked at 18G) and does not come
from this branch. Flagged to the coordinator (#9866) for a test-infrastructure story. Nothing changed here for it.
Step 0 on the inherited head: heap-release-empty-2-precheck GREEN (keke, role n3). The earlier gate2 and plants2
were not accepted as proof (their tested-content records differ from this head), so this run reran them on the
unchanged code: heap-release-empty-2-plants 5/5 CAUGHT (handoff/HEAP-RELEASE-EMPTY-2-plants.txt) and
heap-release-empty-2-gate2, the direct tier against next's merge-base 33afa152e. The role must be synced with
`--base origin/next`, not the parent branch: against the unlanded parent the selection is empty (the superseded
heap-release-empty-2-gate passed in 33 s on nothing). The percall, counts and sweep numbers above still describe
this code; they were not rerun.

## HEAP-RELEASE-EMPTY-3 (continuation, branch task/heap-release-empty-3, code head d0732e71b)

CI red on e0185abd0: `cbench_startup/startup_instr_c` 2249 against the EPYC 7551 limit 2237 (INSTR-REGRESS). Step 0
on the inherited head (shiki, role sh3): clippy rc 0, static rc 0.

Cause (a ptrace single-step count of the static `cbench_startup true`, per symbol, merge base 33afa152e against the
branch; shiki, Xeon E5-2697 v3): the head ran `conv::env_find` out of line for the `MALLOC_PERTURB_` read in
`runtime::start::<false>` (95 instructions: the wrapper's NUL test over the 15-byte name, which folds away when
inlined); the base inlined it at all 5 start-up reads. Fat LTO, one codegen unit: the inliner's choice flipped when
the second tunables reader grew `start`. No feature code ran. startup-pair base vs e0185abd0: +94 to +115 on every
user-mode row (startup_instr_c 2265 -> 2359/2365).

Fix (d0732e71b):
- `conv::env_find` `#[inline(always)]` (a two-line wrapper; a constant name's NUL test folds away), so no start-up
  read depends on the inliner;
- `heap::tunables_from_start` (cold, inline(never)): parses `niji.malloc.keep_empty_slabs` and `glibc.malloc.perturb`
  only when `GLIBC_TUNABLES` is set; both start instances call it through `perturb_from_start` as the base did;
- the static `start` reads `GLIBC_TUNABLES` once for the CPU and heap tunables (one environment scan fewer);
- new conformance program `s03_keep_empty_tunable` (`keep_empty_slabs=0`: 8 MiB of freed small blocks leave at most
  128 resident pages; the default 4 leaves >= 256), run by s03_memory_clauses `d3_33_keep_empty_tunable_at_start`;
- D-3.33 amended (the start-up read, the new test).

startup-pair, merge base vs d0732e71b (heap-release-empty-3-check4, shiki, 5 rounds, min/median/max):
startup_instr_c 2265 -> 2239 (-26), printf 59215 -> 58693 (-523), setloc 54782 -> 54246 (-536), wctype 55256 ->
54715 (-541), startup_kinstr_c within its slack. Intermediate (check2, inline(always) without the single read): +3
on startup_instr_c, the residue two alignment nops and one jmp (codegen layout); the single read removed it.
Layout (fast profile, layout-bins.tsv against the base): start 6031 -> 5895 B, env_lookup 212 -> 181,
setlocale_env_kept 1192 -> 1083; global_locale::replace 712 -> 2041 (find_cached, 836 B, now inlined into it); all
layout contracts ok; "mode locale/tool: 3 windows > windows-fast 2" is printed identically by the base build.

Not rerun: the threshold sweep, the wl counts and cbench_malloc percall (no allocator path changed; the change is
start-up only). keke's own count for this head is the CI instr job's.

## Exact next step

None for this story: land. Do not redo the sweep (table above, raw data on keke). If the CI instr job on keke still reports startup_instr_c over 2237, compare with next's
own count on keke first (the limit has 2 of headroom over its D-3.27 measurement).
