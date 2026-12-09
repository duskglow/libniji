# PRINTF-ONE-ENGINE (handoff, leg 3: PRINTF-ONE-ENGINE-2)

Branch `task/printf-one-engine-2` (stacked on `task/printf-one-engine`), code head `c5bf111fa`. Role shiki role sh3
(Haswell E5-2697 v3). Brief: PRINTF-ONE-ENGINE ("The change"), rulings #9594, #9595. Plan:
docs/plans/STDIO-ENGINE-DESIGN-ANALYSIS.md. Record: records/decisions/D-12/D-12.36.toml. Plants:
handoff/PRINTF-ONE-ENGINE.plants (19).

## What is in
- Legs 1-2 (`f8d48efcd`..`4894a0a40`): one-pass loop `crates/core/src/printf/walk.rs`, routing in boundary
  printf.rs, `Gather` for asprintf/obstack_printf. See git log and D-12.36.
- Leg 3, `8f5078afb`: plants-5 reds fixed (poe-wide-room and poe-lazy-errno ran a test that never sees them; now the
  swprintf exact-fit rows in `swprintf_result_does_not_fit_is_e2big` and clause s12_6_c_p1; the gather plants match
  the printed conformance line); D-12.36 test paths without `tests::` (static records/records-gen were red).
- Leg 3, `f83cbce8a`: skim classes each directive unit with one load from a 128-entry const table; narrow
  `format_general` runs `route::<u8, O, true>` (skim + loop in its own frame; format_at/format_walk unchanged and
  still used by the wide entries). `c5bf111fa`: the skim test requires Whole for positional formats with a floating
  letter (plant poe-skim-floating survived plants-1 without it).

## Measured (release profile, NIJI_FULL_PROFILE=1, plan harness; instr/call, inherited head r1 -> r3)
%.2d 848.4 -> 797.7; %o 849.2 -> 784.7; %p 750.2 -> 712.7; %.*s 798.3 -> 741.8; %.100s 814.3 -> 781.7; fprintf %.*s
913.2 -> 852.5; %a 1972.3 -> 1914.4; %Lf 1498.8 -> 1454.0; swprintf %d 761.8 -> 724.3; %ls 769.2 -> 733.8. Rows ahead
of stock all within 0.1% (%d 0.83x, %.3f 0.62x, %g 0.73x, fprintf %.2f 0.66x, %f 1e300 0.16x); %1$.2f +0.3% (0.98x).
Tables: work dir printf-one-engine-2/{r1,r3}/summary.out on shiki; scripts in that work dir, h/ (rel.sh:
release build + harness + gen3 counts + srcline profile; gen3.c cases 0-6).

## Tried and dropped (do not redo)
- u128 bit-mask class test in the skim: slower (variable 128-bit shifts; skim ~69 -> ~131 on %.2d).
- format_at/format_walk inlined into every caller: swprintf %d worse (fast profile 814 -> 861).
- Writing the integer field into `Out::room` in one bounds test: generic units copy byte by byte and the zero fill
  calls memset (%.100s +93, %p +54).
- Fast-profile counts (plain `cargo xtask so`: thin LTO, 16 CGUs) move with unrelated edits (simple_conv's share
  doubled in a round that did not touch it); judge deltas on release builds only (legs 1-2 measured fast).

## Where %.2d's 798 go (release, perf srcline, before this leg's cut)
simple tier's decline ~190 (format_planned with SimpleFormat::new zeroing ~16, simple_conv ~117), loop ~400
(Spec/flags spills, saturating arithmetic ~56, bounds checks ~25, dbuf zeroing ~10, frame 0x188), skim ~45 now,
entry ~90 (vsnprintf_chk, snprintf, va_long), u64_digits ~29.

## Open
1. Brief target (general rows within 10% of simple twins: %.2d 798 vs %02d 468) not met; the simple tier still runs
   first (ruling #9595). Next: cut the loop's per-directive cost (flags as a bit set, Spec built only on the field
   path, the frame), then measure the loop first on a simple row.
2. %1$.2f stays on the whole-format path (ruling #9594); still to be priced and retired.
3. Brief step 5 rest: %If / grouped floats past 128 bytes allocate; PRINTF-LOOP-FIRST-FORMAT (#9523).
4. fwprintf %d 2.09x: the stream codec side.
5. swprintf exact fit: the reference returns -1 leaving errno unchanged; libniji sets E2BIG (ruling asked).

## Exact next step
Confirm printf-one-engine-2-gate-2 and -plants-2 (shiki; gate-1 green on 303b9467b, plants-1 stopped after
poe-skim-floating survived), then open item 1 with rel.sh rounds (release only).
