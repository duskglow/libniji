# PRINTF-LITERAL-SPAN handoff (after PRINTF-LITERAL-SPAN-2, run 1: refresh)

Branch `task/printf-literal-span-2`, stacked on `task/text-cursor-7` (TEXT-CURSOR chain, not on next yet). Head: the
WIP commit "Skip printf literal runs with the cursor's search, and count them". Role keke:~/w/r2.

## Done (the WIP commit)

- One step for "the next `%` from here": `printf::Unit::find_pct` and `next_pct` (crates/core/src/printf.rs).
  Bytes: `text::find(&mut Known::new(s), b'%')` (the cursor's find, `Is` -> `Unit::find_unit` -> `niji_mem::find_u8`).
  Wide formats are `u32` (not a cursor unit): `LOCAL(no wide cursor unit)` position loop, the same loop the cursor
  runs for wide units.
- Used by every literal scanner: `parse_from`, `walk`, `skim` (now index based: jump to each `%`, then the old
  directive scan; `i` resumes after the letter), `simple_into`, `render_simple`'s `find`.
- Bench proof rows `snprintf_lit200`, `snprintf_lit4000` in bench/c/cbench_opt.c (`"%d"` + 200 / 4000 bytes of a
  37-byte phrase, 512-byte buffer) with informational budgets rows; no instr_limits rows yet (not counted).

## Counts (keke, `cargo xtask so && cargo xtask waste-counts --reference`, tail rows, T = 0 / 4000)

    row                      before (counts0)   step 1 (counts1)   glibc slope
    snprintf_fmt_tail        385 / 24758        467 / 6054         3382 per 4000
    snprintf_big_fmt_tail    385 / 25132        467 / 6428         1093 per 4000

Per byte: 6.09 -> 1.40 and 6.19 -> 1.49. Bar: <= 1.0, and no row worse.

## Open: the two things between this head and COMPLETE

1. **T = 0 regression, +82 instructions** (385 -> 467) for a bare `"%d"`. Not yet located. The search call itself is
   small. Suspects: inlining or register changes in `format_planned`/`simple_into` (simple_into calls find_pct
   twice for `"%d"`: a hit at 0, then an empty slice), or `Known`/`seek` generic glue. Next step: objdump
   `simple_into` and `format_planned::<ToBuffer>` on this head against counts0's head and diff them. Candidate fix if
   it is the empty-slice call: in `next_pct`, return `fmt.len()` before calling `find_pct` when `from >= fmt.len()`.
   That is truly local, not a second search. Check `snprintf_d`/`snprintf_s_d_colon` in `cargo xtask bench
   --compare --counters cbench_opt` too: short literal runs now pay a call per run.
2. **Per-byte cost 1.40/1.49.** It is mostly `niji_mem::find_u8`: SWAR, about 40 instructions per 32 bytes plus a
   6-register prologue (objdump of the product libc.a). The C strlen of the format (`strz(fmt)`) is the small
   remainder. A safe movemask form (`fold` of `u32::from(v == x) << i` over `[u8; 32]`) compiles to SSE2
   `pcmpeqb`/`pmovmskb` (11 instructions per 32 bytes) with standalone rustc at `-C opt-level=3`, but **not at
   opt-level 2**. In the product libc.a it came out scalar (sete per byte) and measured worse: slope 20683
   (counts2, reverted, not on the branch). Workspace `[profile.release]` is opt-level 3 with fat LTO, so the product
   profile (`xtask so`, `Profile::Fast`, `[profile.fast]`: xtask/src/so.rs:1232) is the likely reason. Check its
   opt-level. Options: (a) explicit SSE2 `core::arch` compares (safe without pointer arguments; the load needs a safe
   form, e.g. `_mm_set_epi64x` from two `u64::from_le_bytes`, then check that LLVM fuses it into `movdqu`); (b) give
   niji-mem opt-level 3 in the product profile. Either way, run `cargo test -p niji-mem` (find_u8 against position
   at every length, lib.rs tests) and count every row that reaches find_u8 (stream `read_until`: getline, getdelim).
   `find_u8` is pillar 1's primitive: fix it there, not with a printf-local memchr.
- Step 1's "the boundary's separate format measure goes" (conv.rs `printf_text` / `strz(fmt)`) is NOT done, and
  should not be the next lever. The C-text cursor (`strz::ZText::seek`) also measures each window with the C scanner
  and then runs `find_in` over it, so the per-byte work stays two passes. Revisit only if the counts after 2 show the
  strlen pass above the bar.
- Brief step 2 (plan cache over 40 bytes): not measured yet. Decide after 1 and 2 with `snprintf_lit200`.

## Not done yet

Plants (planned: `next_pct` off by one; skim resumes at `fmt.len()`; render_simple's `find` `+ 1`; a find_u8
block-index bug if it changes; commands `cargo test -p niji --lib printf`, `cargo test -p niji-mem`), gate, precheck,
D-12 row (only if the plan cache changes), release note.
