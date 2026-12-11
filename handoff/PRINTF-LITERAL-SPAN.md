# PRINTF-LITERAL-SPAN handoff (after PRINTF-LITERAL-SPAN-2, run 1, leg 3)

Branch `task/printf-literal-span-2`, stacked on `c8fe40621` (TEXT-CURSOR-7, on next: sync with `--base origin/next`).
Role keke:~/w/r2. Head: see `handoff/reports/PRINTF-LITERAL-SPAN-2.json`.

## Done (do not redo)

- Leg 1: every format reader skips literal runs with one step, `printf::Unit::find_pct` / `next_pct` (parse_from,
  walk, skim, simple_into, render_simple). Bench rows `snprintf_lit200`/`snprintf_lit4000` in bench/c/cbench_opt.c +
  informational budgets rows.
- Leg 2: the byte search vectorized (D-4.75): `niji::bytes::find_u8` (+ out-of-line `find_u8_long`), 16-byte match
  masks, moved out of the `no_builtins` crate niji-mem (which LTO leaves scalar and un-inlined).
- Leg 3: waste limits ratcheted (bench/waste/limits.tsv `snprintf_fmt_tail` 24377 -> 2162, `snprintf_big_fmt_tail`
  24751 -> 2536), release note docs/release-notes.d/PRINTF-LITERAL-SPAN-2.md. records-gen: the tracked views are
  train-owned (nothing to commit). D-4.75 names the processor class (static lab-names was red on the host name).
- Jobs (keke): printf-literal-span-2-plants 7/7 CAUGHT (results handoff/PRINTF-LITERAL-SPAN-2-plants.txt),
  printf-literal-span-2-counts green (slopes 2158 / 2532). printf-literal-span-2-gate was spoiled by my own concurrent
  bench job rebuilding target/niji (never run a product build beside a gate on one role); gate2 started at hand-back.

## Exact next step

Check printf-literal-span-2-gate2; precheck --jobs gate2,plants,counts --head <head>. Then the ruling on the +27.

## Counts (keke, tailcost.c against target/niji/libc.a; loop = snprintf(dst,8,"%d",42), perf stat per call)

    variant (T = 0 / 4000 tailcost; loop)                  fmt_tail        big_fmt_tail    loop
    base c8fe40621                                          385 / 24758     385 / 25132     387
    head (find_pct in simple_into)                          412 / 2570      412 / 2944      414
    simple_into with the scalar search (experiment)         387 / 24760     387 / 25134     389
    simple_into without #[inline] (experiment)              436 / 2594      436 / 2968      438
    find_u8_long #[cold] #[inline(never)] (experiment)      405 / 2565      405 / 2939      407
    no search when the next byte is `%` or at the end       417 / 2565      417 / 2939      419

Per-byte bar (<= 1) MET: 0.54 and 0.63 instructions per literal byte (glibc 0.85 / 0.27 by the premise).

## The +27 at T = 0 (open; RULING NEEDED)

All of it comes from `simple_into` calling the span search (the scalar search there gives 387). It is not executed
search work: with no search run at all for "%d" (the last variant) the count is 417. The out-of-line long-search call
changes how `format_planned` (with `simple_into` inlined) is compiled. `#[cold]` on the long search recovers 7 but marks
every long memchr-style search cold (stream `read_until` too), and the stream rows were not measured: not adopted.
Recommendation: accept the +27 (7% on "%d" alone) for the 10x on literal text, with a follow-up that plans a format
without a call in `format_planned`'s frame (e.g. plan the format once, D-12 plan cache keyed by address and length, so
a repeated format is not re-planned at all), or rule that the +27 must be gone before landing.

## Not done

- Brief step 2 (plan cache over 40 bytes): not changed. The literal re-parse now costs 0.54 instructions per byte,
  under the brief's 1-per-byte threshold for changing the cache, so by the brief's rule no change and no D-12 row.
- Brief step 1's "format measure at conv.rs:2679 goes": `printf_text` measures a `%s` argument, not the format; the
  format's `strlen` at the boundary is still there (about 25-33 instructions on "%d"). Removing it needs the engine to
  stop at the NUL as well as at `%` (a find-either search): next step if the coordinator wants it.

## Informational

- niji-mem's `compare_u8` (and the copy/fill loops) are in the no-LTO crate too: no post-link vectorization or
  inlining. Worth a measured look (not this story).
- keke load ~27 this leg; jobs queued for slots.
