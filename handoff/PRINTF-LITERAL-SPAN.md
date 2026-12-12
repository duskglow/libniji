# PRINTF-LITERAL-SPAN handoff (after PRINTF-LITERAL-SPAN-4)

Branch `task/printf-literal-span-4` (= `task/printf-literal-span-3` + a merge of origin/next 146fbb451 + one commit).
Role shiki sh5 (sync with `--base origin/next`). Head: the hand-back of PRINTF-LITERAL-SPAN-4.

## Done (do not redo)

- Legs 1-3 (SPAN, -2, -3): every format reader skips literal runs with one search (`Unit::find_pct`); the byte search
  `bytes::find_u8` vectorised (D-4.75); waste limits, release note, plants (handoff/plants/PRINTF-LITERAL-SPAN-3.plants).
- Leg 4: merged origin/next; the purity red fixed without tier-named paths. `find_u8_short` folded into `find_u8`;
  `plan_simple<const SHORT>` / `simple_into_short` folded into the one `simple_into` (`#[inline(always)]`). The short
  bound is carried by a type, `bytes::Bounded` (a slice of at most `bytes::SHORT` units, its bound visible to the
  compiler). Boundary: one `format_planned`; a short format planned inline as a `Bounded` slice, a longer one by an
  out-of-line `plan_long`. No LOCAL marker, no measure-sites row. D-4.75 rewritten; limits set to release slopes
  (fmt_tail 2200, big 2566; next has 24377/24751); release note numbers now release counts.
- Plants: handoff/plants/PRINTF-LITERAL-SPAN-4.plants (5). The harness: counts.sh in the story work directory on
  shiki (release build, tailcost rows and an `snprintf(dst, 8, fmt, 42, 42)` loop; base saved as loop-base).

## Release counts (shiki, Haswell-EP; NIJI_FULL_PROFILE=1; per call; base = origin/next 146fbb451)

    layout                                         %d   x=%d  15B   16B   26B   %d %d  T=4000 fmt/big   frame
    base                                           402  437   541   546   641   722    20770/21136      0x138
    H1: two format_planned instances (Bounded / &[u8]) 407  441   551   517   590   760    2578/2944    0x118 x2
    O1: H1 + render_plan out of line               (build red: WINDOW-BIN-BYTES, mode tool 3 windows > 2)
    O2 (kept): one format_planned, plan_long call  410  445   545   540   611   728    2605/2971        0x148

15B `abcdefghijkl=%d`, 16B `abcdefghijklm=%d`, 26B `request %d served, all good`. The loop passes two arguments
(SPAN-3's passed one, so `"%d %d"` formatted a stale register). H1's `"%d %d"` +38: render_simple<ToBuffer> had two
call sites and LLVM left it out of line (perf samples: 48% in render_simple; base and O2 inline it). SPAN-3's own
shape (format_planned + format_planned_long) is the same two-site shape: its approval rested on fast-profile counts.

## Open (RULING NEEDED)

Neither shape meets the coordinator's bar (no-literal rows at most +5, long gains kept): O2 `"%d"` +8 (2.0%), H1
`"%d %d"` +38 (5.3%). With LLVM's inliner as it is, one render_simple call site needs the long-plan call in the
planner's frame; two sites lose the inlining. Recommendation: accept O2 (worst row +8; literal text 8x; 16+ byte formats
6-30 fewer). The systemic follow-up: render_simple's argument readers generic instead of `&mut dyn FnMut`, so its
cost no longer depends on being inlined.

## Exact next step (refresh of PRINTF-LITERAL-SPAN-4)

Code is final at af82d0b69 (tree 3bf4df24); its jobs were green there (shiki): gate printf-literal-span-4-gate rc 0,
plants printf-literal-span-4-plants 5/5 CAUGHT, counts above. handback-check on e8e970537 is red only because origin/next
moved to 452915048 after the merge (gate/plants "tested other content"), and because counts/base ran through
`jobrun --script`, which leaves no tested-content record. To finish:
1. `git merge origin/next` (expect no conflict in these files), sync, `cargo xtask precheck`.
2. Plain `jobrun` (not `--script`), labels `printf-literal-span-4-<suffix>` (new suffixes): gate, plants
   (handoff/plants/PRINTF-LITERAL-SPAN-4.plants, new RAM dir), counts (kind counts: `sh <story work dir>/counts.sh sh5`).
3. Baseline: a clean worktree at the new merge base, synced with `--base`, `jobrun <label> baseline` with counts.sh.
4. Report json `jobs`, then handback-check; hand back DO NOT LAND + the RULING NEEDED above (unless the ruling came).

## Not done

- Plan cache over 40 bytes; the format's `strlen` at the boundary (see SPAN-3's notes: below the brief's thresholds).
