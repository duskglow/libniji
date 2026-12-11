# MEMCPY-CLASS-TABLE: per-class rep-string thresholds (measurement)

Branch `task/memcpy-class-table`; code: `tools/probe/rep_sweep.{c,sh}`, `rep_sweep_run.sh`, `rep_sweep_table.py`; results:
`docs/saturation/03-memory-and-string-kernels.md` (last section), tables `handoff/memcpy-class-table/*.tab`.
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
