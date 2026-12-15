# SEGMENT-GAPS-CLOSED: handoff (leg 1 done, leg 2 next)

Branch `task/segment-gaps-closed`, head 8395441d7 (commit body says WIP: proof not run yet). Role shiki:~/w/sh4.

## Done (leg 1)
- Rule (D-X.288, row in plan/07-decisions/x-implementation-decisions.md): the read-only PT_LOAD of libc.so.6 and
  ld.so starts on the page after the text. `RO_LEAD` (`.niji_ro_lead`, xtask/src/so/checks.rs): output section at
  `ALIGN(CONSTANT (MAXPAGESIZE))`, `KEEP` of an empty `"a"` input from `ro_lead_object` (generated .o), padded to
  `ALIGN(ALIGNOF(.startup_ro))` (libc, in `RODATA1_FIRST`) or the text's 64 KiB phase (ld.so, `ldso_phase_script`).
  The lead object is an input of both libc links (so.rs `link_libc`, reused by the relink) and of `LdLink::link`.
- Checks: `segment_gap_errors`/`check_segment_gaps` (each PT_LOAD starts on the page the previous ends on) run in
  `check_libc_so` and `check_interp_ro_phase`; `read_only_segment_errors` now wants `.startup_ro` at the RO
  segment's first address on its alignment; `interp_ro_phase_errors` now reads `readelf -SW` (.rodata vs .text).
- Test extended: so/tests.rs `startup_group_first_keeps_one_read_only_segment_at_every_text_size` (libc shape and
  ld.so shape, 16 text phases; no gap with the rules, gaps without). 3 related unit tests pass on sh4.

## Toy findings (do not redo; scripts in ~/work/SEGMENT-GAPS-CLOSED/ on shiki)
- A pad with no input section: GNU ld 2.42 makes it NOBITS WA in the text segment (RWX). `(READONLY)` type: NOBITS,
  own extra PT_LOAD. A pad inserted at the text's end byte or with `-z max-page-size=0x10000`: joins the R E
  segment (padding executable). Page-aligned pad + empty "a" input with the real 4 KiB max page: correct.
- Header rewrite survives strip/objcopy, but ld.so's file has no padding behind its gap (offset 0x80000 maps vaddr
  0x81000): rejected.
- Base (origin/next 476ae555) layout: libc text ends page 0x3ef000, RO at 0x3f0000 (1-page hole); header and RW
  segments already gapless. ld.so text page end 0x80000, .rodata 0x81000 (offset 0x80000).
- Correction: `executable_segment_errors` on next is intact (I misread a spliced sed range at first).

## State of jobs
- `segment-gaps-closed-so-head` (build, `cargo xtask so` of 8395441d7) started 07:2xZ; base products saved in
  shiki:~/work/SEGMENT-GAPS-CLOSED/base/ (libc.so.6, ld-linux-x86-64.so.2 of 476ae555).

## Next steps (leg 2)
1. `~/bin/jobwait segment-gaps-closed-so-head`; if red, read the failing check (likely a layout contract that
   expects the RO segment start, e.g. STARTUP-DATA-WINDOWS, or hot_text checks) and adapt. Inspect
   `readelf -lW` of both products: no gap, `.niji_ro_lead` in the R segment, not R E.
2. Plants (docs/plants.md lines, `cargo xtask plants`): (a) drop `KEEP(*(.niji_ro_lead))` padding -> layout test
   and `segment_gap_errors` red; (b) `segment_gap_errors` comparing `<=` / always Ok -> layout test red;
   (c) `read_only_segment_errors` back to `at != ro[0]` -> layout test red; (d) `interp_ro_phase_errors` always Ok.
3. Proof (docs/plans/TRUST-KERNEL-COST/ scripts: smaps.sh, setup*.sh, swap*.sh, summ.py): VMA list ASLR off (no
   `---p` hole inside libc, no anon map inside ld.so); 15 paired rounds kernel instr head vs base with floor copy;
   faults and user rows <= next. Pair base = saved base dir.
4. Gate: `cargo xtask precheck`, `cargo xtask affected --run` (label segment-gaps-closed-gate); §9 start-up checks:
   `cargo xtask test` products step and `NIJI_FULL_PROFILE=1 cargo xtask so && NIJI_FULL_PROFILE=1 cargo xtask
   nextest --test hot_text_products` (label segment-gaps-closed-release-layout).
5. Final commit subject without WIP body line; release note `docs/release-notes.d/SEGMENT-GAPS-CLOSED.md` (one line:
   fewer mappings per start); report json; handback-check; JOBS: gate, plants, counts, release layout gate.
