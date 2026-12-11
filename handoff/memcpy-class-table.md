# MEMCPY-CLASS-TABLE: per-class rep-string thresholds (measurement)

Branch `task/memcpy-class-table`; code: `tools/probe/rep_sweep.{c,sh}`, `rep_sweep_run.sh`, `rep_sweep_table.py`; results:
the section at the end of this note (the saturation file is train-owned; a register row follows via a record), tables `handoff/memcpy-class-table/*.tab`.
Kind planning; JOBS are the two timing sweeps (below). No library code changed.

## Result (coordinator note: narrowed plan accepted: memset per class + memcpy check on the classes we have)
- memset: threshold 2,048 beats 1,280 by 6-10 % (Ivy Bridge) and 30-33 % (Skylake-SP) at 1,536 B, no row worse beyond noise; the
  classes agree, so the answer is ONE global value (FILL_ERMS_MIN 1,280 -> 2,048 or between), not a per-class table.
  Follow-up story: sweep 1,280 / 1,408 / 1,536 / 1,792 / 2,048 and check the `wl_percall` memset histograms, then change the constant.
- memcpy: shipped per-class policy holds on both classes; one lead: Skylake-SP window start 4,096 vs 5-6 KiB (about 6 % at 4 KiB).
- Lead: memset has no upper window (vector fill 0.43-0.50 of rep stosb at 48-512 KiB on Skylake-SP).

## Pending (exact sweeps for the unmeasured classes)
- Zen 3 / FSRM P-core host (natsumi; ops #447 waits for Yohane): book, then run `rep_sweep_run.sh` as is
  (binary `rep_sweep_niji` built from `tools/probe/rep_sweep.c`, static against libniji; `~/bin/timing <label> bash run.sh`).
- N100: its name does not resolve from chisato (needs adding); booking #192 was made and cancelled unused.
- Add a no-tunable column (shipped default) to `rep_sweep.sh` for the memcpy comparison.

## Process notes
- One ad hoc `scp` of a 14-line script to kotori before I read the lab_copy rule (section 17); every later copy used lab_copy.
- I read `state/COORDINATOR-STATE.md` with one grep for the timing-host list (names); nothing else from it.
- kanon is not bookable (ops refused); mei = Skylake-SP; the first mei launch was queued behind the booking, the relaunch re-ran the
  same script (second run overwrote the first, same size).
- Timing runs on kotori and mei: jobs `memcpy-class-table-sweep` on each.

### Rep-string thresholds per CPU class (MEMCPY-CLASS-TABLE, 2026-12-11)

`tools/probe/rep_sweep.sh` (+ `rep_sweep.c`, `rep_sweep_table.py`): static libniji program, `memset` / `memcpy` at 512 B to 1 MiB
(23 sizes, two placements: `a0` aligned, `d600` destination 600 bytes after the source for copies, +7 for fills), thresholds
512 / 1,280 / 2,048 / 4,096 / never set through `glibc.cpu.x86_rep_stosb_threshold` / `x86_rep_movsb_threshold`, 9 interleaved
rounds, ns per call (best of 7 batches), ratio of each threshold to the same round's 1,280 run, median of 9. Booked timing hosts:
Ivy Bridge (ERMS, no AVX2) and Skylake-SP (ERMS, AVX2, AVX-512F). Tables: `handoff/memcpy-class-table/*.tab`. Not measured:
N100 (its host name does not resolve from the build-and-agent host), Zen 3 / Ice Lake+ FSRM P-cores (pending a booking).

* **memset, 1,280 is too low on both classes.** Threshold 2,048 against 1,280 (ratio < 1 is faster): 1,536 B 0.942 (a0) / 0.904
  (d600) on Ivy Bridge, 0.704 / 0.675 on Skylake-SP; every other row 0.99-1.02 (Skylake-SP d600 98304 B 0.935 a gain; Skylake-SP
  a0 98304 1.038 and d600 65-98 KiB scatter 0.98-1.03 are within the run-to-run spread of those rows, which also move by
  1.00-1.03 at 4,096). Threshold 4,096 adds 2,048 B (0.955 / 0.924 Ivy Bridge, 0.836 / 0.850 Skylake-SP) but at 3,072 B
  Skylake-SP is 1.127 / 1.136 (`rep stosb` wins there): so the best single value of the five is 2,048 on both classes. This passes
  the decision rule (at least 5 % on a row, no row worse beyond noise) but **as one global value, not a per-class table**: the two
  classes agree. The optimum lies between 1,536 and 2,048 (not swept; 1,280, 1,536, 1,792 and 2,048 are the next points).
* **memset, large sizes (not a threshold question, a lead):** "never" is 0.94-0.95 (Ivy Bridge, 48-256 KiB) and 0.43-0.50
  (Skylake-SP, 48 KiB to 512 KiB) of `rep stosb`'s time, and 1.1-1.3 (Ivy Bridge) / 1.4-1.5 (Skylake-SP at 768 KiB-1 MiB, where
  the vector fill falls back) above that. `FILL_ERMS_MIN` has no upper window as `rep movsb` has; a window 48 KiB to about 512 KiB
  would be a different story (needs the per-call histograms of `validation/wl_percall` first; none consulted here).
* **memcpy, the shipped policy holds on these two classes.** Ivy Bridge: the 6,144 start (rows 6-12 KiB `rep movsb` 1.01-1.03 faster
  than the vector copy; below 4 KiB the vector copy 0.81-0.91 of `rep movsb`) agrees with D-4.14. Skylake-SP: 4,096 start, window
  to 64 KiB: at 1.5-3 KiB "4,096" is 0.51-0.85 of 1,280 as shipped; 6,144-16 KiB `rep movsb` is 1.13-1.46 faster than the
  vector copy. **One row disagrees with D-4.14:** at 4,096 B (a0) "never" (vector copy) is 0.938 of `rep movsb` in wall ns
  (d600, not windowed, 0.993); D-4.14 measured 0.90 in cycles:u for `rep movsb`. The window start 4,096 -> about 5-6 KiB is a
  candidate worth about 6 % at that one row; not measured at 5,120 / 6,144 here. No per-class entry is justified from this run.
* Not covered: the shipped default (no tunable) was not run as its own column, so the `memcpy` columns compare tunable values, not
  the shipped per-class window; FSRM P-cores: pending.
