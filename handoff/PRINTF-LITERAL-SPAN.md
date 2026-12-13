# PRINTF-LITERAL-SPAN handoff (after PRINTF-LITERAL-SPAN-5)

Branch `task/printf-literal-span-5` (= `task/printf-literal-span-4` 586cef7f0 + handoff records only; code as
af82d0b69, origin/next a9905c0ed merged). Head: the hand-back of PRINTF-LITERAL-SPAN-5.

## PRINTF-LITERAL-SPAN-5 (jobs-only leg; ruling #12030 accepted the kept shape)

No code change; no merge needed (origin/next a9905c0ed already in the head). On keke r5, head 586cef7f0:
clippy, static and precheck green; `printf-literal-span-5-gate` (direct tier) rc 0;
`printf-literal-span-5-plants` 11 of 11 CAUGHT (handoff/plants/PRINTF-LITERAL-SPAN-5.plants: SPAN-4's 5 plus
SPAN-3's 6 whose code is still on the branch; results handoff/PRINTF-LITERAL-SPAN-5-plants.txt);
`printf-literal-span-5-counts` (`cargo xtask bench --compare --counters cbench_opt`, release) rc 0.
SPAN-3's `high-half-shift` was left out: the check of its pattern was refused by the heredoc hook (`<<` in a grep).

Release instructions per call (keke, Zen 1), libniji / glibc: snprintf_d 491.2 / 582.7, snprintf_lit200
695.6 / 765.7, snprintf_lit4000 2744.1 / 3633.9, snprintf_s_d_colon 931.0 / 955.7, snprintf_ls_line
2487.1 / 2434.8. No baseline job: base cbench_opt has no lit rows, and #12030 already settled the short-row cost.
The gate's page-fault WARNs (358 of 345, 1162 of 1125) appear the same in every keke gate of the night (not this branch).

---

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

## Ruling (resolved: #12030 accepted O2, the kept shape)

Neither shape meets the coordinator's bar (no-literal rows at most +5, long gains kept): O2 `"%d"` +8 (2.0%), H1
`"%d %d"` +38 (5.3%). With LLVM's inliner as it is, one render_simple call site needs the long-plan call in the
planner's frame; two sites lose the inlining. Recommendation: accept O2 (worst row +8; literal text 8x; 16+ byte formats
6-30 fewer). The systemic follow-up: render_simple's argument readers generic instead of `&mut dyn FnMut`, so its
cost no longer depends on being inlined.

## State after the refresh leg (PRINTF-LITERAL-SPAN-4, leg 2)

Code unchanged since af82d0b69. Merged origin/next again (6bc60542a, no conflicts); the merge brings no printf,
bytes or format-boundary change (only `open_memstream`'s read-back fields in crates/boundary/src/stdio.rs and
tests), so the base counts above (origin/next 146fbb451) still describe the base's printf path. Jobs on the merged
head (shiki, plain jobrun): printf-literal-span-4-gate2, printf-literal-span-4-plants2 (RAM dir plants-2),
printf-literal-span-4-counts2 (counts.sh sh5, started after the gate in the same role). Handed back PENDING JOBS
near the wall-time deadline; no fresh baseline job ran on the new merge base (the role was busy with the gate and
counts, and the base's printf code is the same as 146fbb451's).

## Exact next step

The ruling above is resolved (#12030: kept shape accepted). Land `task/printf-literal-span-5` through the train. The
short-row residual and generic render_simple readers are PRINTF-PLAN-ONCE's, not this chain's (no further SPAN legs).


## Not done

- Plan cache over 40 bytes; the format's `strlen` at the boundary (see SPAN-3's notes: below the brief's thresholds).
