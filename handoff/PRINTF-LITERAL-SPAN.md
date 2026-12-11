# PRINTF-LITERAL-SPAN handoff (after PRINTF-LITERAL-SPAN-3)

Branch `task/printf-literal-span-3` (continues `task/printf-literal-span-2`), stacked on `c8fe40621` (TEXT-CURSOR-7, on next: sync with `--base origin/next`).
Role keke:~/w/r4. Head: the hand-back of PRINTF-LITERAL-SPAN-3.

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
- PRINTF-LITERAL-SPAN-3: the planner's frame (coordinator ruling on the +27). `format_routed` sends a format of more
  than 15 bytes (`pf::SHORT_FMT` = `bytes::SHORT`) to an out-of-line `format_planned_long` (vector search through
  `simple_into`); `format_planned` plans with `simple_into_short` (the plain loop alone, `bytes::find_u8_short`), so
  its frame holds no call to the long search. Both render through one inline `render_planned`. D-4.75 extended;
  release note numbers updated; the simple-formats test asserts the short planner's plan equals `simple`'s. Plants:
  handoff/plants/PRINTF-LITERAL-SPAN-3.plants (SPAN-2's 7 + short-planner + long-format-route).

## Layouts measured (keke, Zen 1; tailcost.c and an snprintf(dst, 8, fmt, 42) loop against target/niji/libc.a)

    layout                                                   T=0  T=4000 fmt/big   %d   x=%d  15B   16B   26B   %d %d
    base c8fe40621                                           385  24758/25132      387  426   535   541   647   911
    SPAN-2 head (find_pct in the planner)                    412  2570/2944        414   -     -     -     -     -
    A: 16-byte head search in the planner, long run -> out-of-line planner          421  2879/3252   423  466  -  -  -  -
    A': A with a long run -> the general path (no new call)  417  4852/5229        419  462    -     -     -     -
    G: length check first in format_planned, tail call      398  2592/2966        400  439   554   523   591   902
    I: length check in format_routed (the caller)           391  2571/2945        393  435   544   502   570   908
    J (kept): I with simple_into_short not #[inline(always)] 390  2571/2945        392  434   543   502   570   903

15B = `abcdefghijkl=%d`, 16B = `abcdefghijklm=%d`, 26B = `request %d served, all good`. format_planned's frame:
base 0x108, J 0x128: something besides the search still moves it; not found this run (no callgrind on keke; the
sampled annotate skids onto instructions after calls).

## Open: the residual +5 (RULING NEEDED)

"%d" 390 against 385 (+5, 1.3%); short formats with text +8/+9; formats of 16 bytes or more faster than base
(-39 to -77), the literal-text 10x kept. Recommendation: accept, or a follow-up that finds the frame's remaining
change (diff fp-base.s / fp-j.s in the job directory, or a callgrind-capable host).

## Exact next step

Read the jobs named in the hand-back (gate, plants3 = the corrected plants file, plants2 = its short-planner plant alone, bench); then the ruling on the +5.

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
