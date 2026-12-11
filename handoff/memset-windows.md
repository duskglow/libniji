# MEMSET-WINDOWS: per-class rep stosb bounds (leg 1: measured; leg 2: implemented, leg 3: gate+plants green; MEMSET-WINDOWS-2: DO NOT LAND until the final-build timing)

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

## MEMSET-WINDOWS-3 (12-11): hand-back DO NOT LAND, no work (coordinator note 05:55Z: chain stopped by design)
* Step 0 on head 8055f7dcc (mei s1, foreground): `cargo xtask clippy` rc 0, `cargo xtask static` rc 0. No job.
* A timing-kit draft (build base at merge-base 1ff4cfa16 from mei ~/wl/src and the head, link rep_window, 1-round
  dry run) is at mei:~/work/MEMSET-WINDOWS-3/kit.sh; its job was cancelled while queued and never ran. The kit must
  end under ~/work/<story>/ for tools/lab_copy.sh to take it to kotori (timing hosts have no compiler).

## Exact next step (a later story or leg): the final-build timing below, on booked hosts after the snapshots
Then rebase or merge onto next if the brief names it, rerun the direct gate and plants, and hand back COMPLETE if
the timing passes.

## Timing still owed (after the snapshots, a quiet booked mei, then kotori)
1. On shiki build rep_window statically against base (origin/next) and this head (recipe in rep_window.c header),
   copy with tools/lab_copy.sh, run `rep_window.sh out.tsv 11 base=<bin> new=<bin>` under ~/bin/timing on mei and
   kotori. Pass: new's def column matches the faster kernel on each Skylake-SP memset row; Ivy Bridge new == base.
2. Same run: copy a0/c0 at 4,096-5,120 decides the memcpy start (move to 4,608 only if c0 agrees with a0).

## Not to redo
The Ivy Bridge memset sweep (both hot leads reverse cold). The Skylake-SP memset sweep (hot and cold, leg 1).
