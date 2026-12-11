# PRINTF-LITERAL-SPAN handoff (after PRINTF-LITERAL-SPAN-2, run 1, leg 2: refresh)

Branch `task/printf-literal-span-2`, stacked on `c8fe40621` (TEXT-CURSOR-7, now ON next: sync with
`--base origin/next`). Role keke:~/w/r2. Head: the WIP commit "Inline the short byte search, and search printf literal
runs with it directly" (3fe56d4cc), plus this note's commit.

## Done (do not redo)

- Leg 1: every format reader skips literal runs with one step, `printf::Unit::find_pct` / `next_pct` (parse_from,
  walk, skim, simple_into, render_simple). Bench rows `snprintf_lit200`/`snprintf_lit4000` in bench/c/cbench_opt.c +
  informational budgets rows.
- Leg 2, the byte search vectorized (D-4.75, records/decisions/D-4/D-4.75.toml): `niji_mem::find_u8` moved to
  `niji::bytes::find_u8` (+ `find_u8_long`), written as 16-byte match masks (`hits`: a bool-shift fold that LLVM emits
  as pcmpeqb/pmovmskb). WHY it moved: `#![no_builtins]` crates are compiled outside LTO, and under LTO the vectorizers
  run only post-link, so ANY loop in niji-mem stays scalar and is never inlined (proved: two-crate fat-LTO test on keke,
  48 `sete` vs SSE2 inlined; also the product). `find_u8`'s short loop (< 16 bytes) is `#[inline(always)]`, the body
  out of line. printf's byte `find_pct` calls `bytes::find` directly (no `Known`/`seek` wrapper: same unit search);
  `simple_into` is `#[inline]`. stream `read_until` uses `crate::bytes::find_u8`. Tests: core
  `bytes::tests::find_u8_answers_the_first_match_at_every_length_and_position` (moved niji-mem's find tests there).
  `cargo test -p niji-mem -p niji --lib` was green on the first move (277 + 5); NOT rerun after the inline changes.
- Plants file written, not run: `handoff/plants/PRINTF-LITERAL-SPAN-2.plants` (7: 4 on find_u8, 3 on printf span).

## Counts (keke, own tailcost build of bench/waste/tailcost.c against target/niji/libc.a, fast profile)

    row (T = 0 / 4000)        base c8fe40621   leg 1        leg 2 now
    snprintf_fmt_tail         385 / 24758      467 / 6054   412 / 2570   (0.54 instr/byte; glibc slope 3382)
    snprintf_big_fmt_tail     385 / 25132      467 / 6428   412 / 2944   (0.63 instr/byte; glibc slope 1093)
    snprintf(dst,8,"%d",42) loop, perf stat: base 387, now 414 per call.

Per-byte bar (<= 1) MET on both. Open: T = 0 is +27 over base (the brief: no printf row worse).

## Exact next steps

1. T = 0 +27. Base profile (perf record, loop.c in ~/work/PRINTF-LITERAL-SPAN-2 on keke): format_planned 244 (incl.
   simple_into), simple_conv 50, __vsnprintf_chk 48, strlen 25. Now: format_planned 274 (simple_into inlined again),
   simple_conv 22, vsnprintf_chk 50, strlen 33, snprintf_chk 17. Look at the "%d" path in format_planned/simple_into
   (perf annotate) for what the find adds; e.g. the seek-free find now still forces callee-saved registers in the loop
   because of the `find_u8_long` call. If it cannot reach 385 cheaply, report the residual as a `cost` impact with the
   gain (lit rows 10x faster) and RULING NEEDED, never hide it.
2. Run `cargo xtask bench --compare --counters cbench_opt` (release build) for snprintf_d, snprintf_s_d_colon,
   snprintf_lit200/4000 and other printf rows; any worse row = must fix or rule.
3. Ratchet: lower bench/waste/limits.tsv `tail snprintf_fmt_tail 24377` and `snprintf_big_fmt_tail 24751` to the new
   slopes (about 2160 / 2540 + margin as the file's convention); add instr_limits rows for snprintf_lit200/4000 if the
   convention asks. Then run `cargo xtask records-gen` (D-4.75), and `cargo xtask waste-counts` as the counts job.
4. docs/release-notes.d/PRINTF-LITERAL-SPAN-2.md (printf literal text about 10x fewer instructions).
5. Precheck, then plants (`cargo xtask plants handoff/plants/PRINTF-LITERAL-SPAN-2.plants --dir /dev/shm/claude/
   PRINTF-LITERAL-SPAN-2/plants-1 --timeout 600`) and gate (`cargo xtask affected --run`) as jobrun jobs.
- Brief step 2 (plan cache over 40 bytes): with literal runs at 0.54/byte the re-parse of a long format is under the
  bar already: decide with snprintf_lit200 counts in step 2; likely no change (then no D-12 row).

## Informational

- niji-mem's `compare_u8` (and the copy/fill loops) are in the no-LTO crate too: they get no post-link vectorization
  or inlining. Worth a measured look (not this story).
- keke jobs queued 10+ min for a slot this leg (load ~21).
