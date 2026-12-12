# MEMSET-WINDOWS: per-class rep stosb bounds (leg 1: measured; leg 2: implemented, leg 3: gate+plants green; MEMSET-WINDOWS-4: Ivy Bridge final-build A/B done, Skylake-SP owed; -5: gate+plants, A/B with the coordinator)

Branch `task/memset-windows`. Probe: `tools/probe/rep_window.{c,sh}`, `rep_window_table.py` (lab-only; c0 = cold
copy placement added in leg 2, not yet run). Tables: `handoff/memset-windows/{ivybridge,skylakesp}.tab`. Hosts:
kotori (Ivy Bridge), mei (Skylake-SP). Jobs (shiki:~/w/sh4): memset-windows-gate, memset-windows-plants.

## Decision rule (coordinator #10601)
A bound moves only where the new choice is not slower at any placement, cache-hot (a0, a16, u7) or cold (c16).

## Done (leg 2)
* `cpu::FillWindow { from, gap }`, `fill_window(erms, fsrm, avx2, avx512f, threshold)`: ERMS + AVX2 + AVX-512F +
  no FSRM -> from 2,560, gap 36,864..1,048,577 (`FILL_AVX512_NO_FSRM`); else `FILL_DEFAULT` (1,280, no gap);
  tunable -> (t, no gap). `FillWindow::takes_erms` is the one predicate (hot::bulk_fill, which reads the window
  lazily only when ERMS is set; conv::fill; selftest). init_with writes the window every time (it used to keep a
  tunable start across a later decision without one). force_erms installs FILL_DEFAULT (host-independent tests).
* fold.S memset entry: `.Lset_window` (one fused cmp/jae on the rep path when there is no gap) and `.Lset_gap`;
  words `niji_machine_fill_gap_from` (-1) / `_to` (0) in the padding of the move_span line; ffi declarations.
* Self-test watch: `selftest::watch_fill_large(d)` / `fill_large_hits()` count `hot::fill_large` calls for one
  destination (selftest feature only), so the test sees which path the asm entry took.
* Tests: bulk_kernel_choice_follows_the_cpu_flags extended. Plants: 6 (scratch plants.txt, copied to
  shiki:~/work/MEMSET-WINDOWS/plants.txt). D-4.14 amendment MEMSET-WINDOWS, release note.
* memcpy Skylake-SP window start stays 4,096: the hot sweep says 4,608 (vector 0.62-0.94 to 4,096, tie at 4,608),
  but the older paired-cycles record says rep 0.90 at 4 KiB, and the cold copy is not measured. Not changed.

## Coordinator note 12-11 04:08Z
Booking 195 on mei cancelled (releases first). Hand back; timing runs after the snapshots on a quiet host.

## Done (leg 3): hand-back COMPLETE
* shiki memset-windows-gate on code head a8086e278 (files verified identical by sha1): focused test, clippy, static,
  affected --run all ok, rc=0. Edge WARNs (hot_text init_short_programs 345/345, fork child 715/715) are exact-ratio
  bounds at their recorded value, not moved here.
* shiki memset-windows-plants-3: 6 plants, 5 CAUGHT, 1 WARN-NO-MSG (fill-from-gt: caught by
  bulk_kernel_choice_follows_the_cpu_flags at the default start, "fill 1280", before the msg:2560 row). Results in
  handoff/MEMSET-WINDOWS-plants.txt. Report: handoff/reports/MEMSET-WINDOWS.json.

## Done (MEMSET-WINDOWS-2, 12-11): hand-back DO NOT LAND (coordinator note 05:13Z: releases first, no bookings)
* The train-owned view plan/07-decisions/s04-byte-arrays-and-strings.md matches next (restored at ab111367c; the
  amendment lives in records/decisions/D-4/D-4.14.toml).
* shiki memset-windows-2-check on tree ab111367c: `cargo xtask clippy` and `cargo xtask static` ok, rc=0.
* No code change and no timing in this leg. Flag #10680 (info): the Skylake-SP sweep the note names is already
  done (leg 1, skylakesp.tab). Cold c16 vec/rep is 0.55-0.67 at every size from 1 KiB to 8 MiB. Hot a0/a16: vec
  wins at 1,024-2,560 and 36 KiB-1 MiB. u7 at 36-64 KiB: median 0.70-0.76 but p90 1.06-1.13 (counted as a tie).
  So the Skylake-SP change meets the #10601 rule on these tables. What is still owed is timing the final build.

## MEMSET-WINDOWS-3 (12-11): DO NOT LAND, no work (chain stopped by design). Step 0 green on 8055f7dcc.

## MEMSET-WINDOWS-4 (12-12): hand-back INCOMPLETE (coordinator ruling on #11537: no mei window now)
* Step 0 on 7ba2d0625 (mei s4, foreground): `cargo xtask clippy` rc 0, `cargo xtask static` rc 0.
* Premise rechecked on next: FILL_ERMS_MIN 1,280, memcpy Skylake-SP start (AVX2_ERMS_WIDE) 4,096. The branch merges
  cleanly with next (merge-tree), and next changed no fill code since the merge base 1ff4cfa16, so the A/B below
  (merge base against head) stands for current next.
* Timing kit, mei:~/work/MEMSET-WINDOWS-4/kit (also on kotori): rep_window-base (1ff4cfa16, built in s4 synced from
  a clean merge-base worktree, job memset-windows-4-kit-base, kind baseline), rep_window-head (7ba2d0625, code
  a8086e278; job memset-windows-4-kit-head), the probe sources, and run.sh one level up
  (`run.sh <name> <rounds>`: sha1s, CPU, load, rep_window.sh, table). One round takes 5 s on either class.
* Ivy Bridge DONE (kotori, booking 199 active 04:27Z, cancelled 04:29Z; job memset-windows-4-ivb, 31 rounds):
  table handoff/memset-windows/ab-ivybridge.txt (from handoff/memset-windows/ab.py). new/base per row 0.986-1.015,
  mean per placement 0.999-1.001: the class is unchanged, as the design intends. At 1,024 bytes (hot a0/a16/u7)
  new/base is 1.013-1.015 (p10 1.006-1.012). That path is the same code at the same addresses in both binaries
  (memset, hot::fill_large and the window word share addresses, by nm). 1,024 is the first size each placement's
  loop measures, and rep_window.sh always runs base before new in a round, so this reads as an order or warm-up
  effect of the harness. If it matters, make rep_window.sh rotate the binaries too.
* Plants: fill-from-gt's msg now names its real failure ("fill 1280 erms true"). The plants job has 6/6 CAUGHT.
* Skylake-SP NOT DONE: booking 198 on mei stayed pending 04:11-05:14Z (mei is the CI host and story jobs kept
  starting, load ~40). The coordinator cancelled it and ruled: no mei window now.

## MEMSET-WINDOWS-5 (12-12, branch task/memset-windows-5): hand-back INCOMPLETE, Skylake-SP A/B owed to the coordinator
* Step 0 on 5d678fa85 (shiki sh3, foreground): `cargo xtask clippy` rc 0, `cargo xtask static` rc 0.
* Kit on mei unchanged: rep_window-base 21c210ad, rep_window-head 11d41990.
* next moved 894 commits since the merge base 1ff4cfa16. In cpu.rs it only wraps the existing statics in
  `niji_kernel::phase!` (start-up placement), plus a `publish_fill_erms_from` doc/cfg note. The fill code (fold.S memset
  entry, hot::fill_large, the window test) is unchanged. The branch adds no statics. merge-tree with next is clean.
  The kit's A/B (merge base against head) still measures the window change.
* Booking 200 on mei (11:23Z) was cancelled at once: at 11:21Z the coordinator held the story for the A/B it runs
  itself in the 22:00Z ops window (#11673, #576), after this run's deadline. Flag #11687 (info).
* shiki memset-windows-5-plants: 6/6 CAUGHT (handoff/MEMSET-WINDOWS-5-plants.txt). shiki memset-windows-5-gate-2:
  direct gate against next's merge base (25 changed paths). The first gate (memset-windows-5-gate) was empty:
  the role was synced with `--base origin/task/memset-windows-4`, which is this head, so 0 changed files.

## Exact next step (next leg, after the coordinator's 22:00Z mei run and unhold): read the Skylake-SP table
1. The coordinator runs `bash ~/work/MEMSET-WINDOWS-4/run.sh skylakesp 31` on mei. It writes
   `~/work/MEMSET-WINDOWS-4/kit/skylakesp.tsv` (and `.table`). Kit check if rerun: base 21c210ad, head 11d41990.
   If the kit is gone, rebuild with handoff/memset-windows/build.sh. It syncs nothing, so sync the role first:
   the base from a clean worktree at 1ff4cfa16, then the head.
2. Not needed if the coordinator ran it: `~/bin/timing <label> bash ~/work/MEMSET-WINDOWS-4/run.sh skylakesp 31` (about 3 min).
3. `python3 handoff/memset-windows/ab.py skylakesp.tsv`. Pass: on every memset row, new's def picks the faster kernel
   (or the row is a tie) and new/base is not above 1 beyond noise. Rows to watch: 2,560-2,816 (window start) and
   32-36 KiB, 1 MiB (the gap ends). The copy a0/c0 rows at 4,096-5,120 decide memcpy's start: move it to 4,608 only
   if c0 agrees with a0 (no code for that on this branch).
4. Pass: hand back COMPLETE, with the gate and plants on the final head. Fail at a row: move that bound or drop the
   gap per the #10601 rule, then gate, plants and the timing again.

## Not to redo
The Ivy Bridge memset sweep (both hot leads reverse cold). The Skylake-SP sweep (hot and cold, leg 1). The Ivy Bridge
final-build A/B (MEMSET-WINDOWS-4). Gate and plants on this code (MEMSET-WINDOWS-5; rerun only if code changes).
