# MEMCPY-CLASS-TABLE: does a measured per-CPU-class `rep movsb` threshold beat the hand choice?

Id: MEMCPY-CLASS-TABLE
Kind: measurement (timing; booked hosts); no product change
Size: S
Premise: D-4.14 uses `rep movsb` / `rep stosb` from 1,280 bytes on every ERMS CPU, measured on one i9-14900KF. The
saturation register lists FSRM P-cores (Ice Lake+, Zen 3+) and 64 KiB to 1 MiB as not measured. BUILD-PGO-BOLT-PROBE
ruled out build- or install-time tuning (not reproducible) and proposed committed data instead: a table CPU class ->
threshold, read by `boundary::cpu` at start-up, the tunable `niji.cpu.rep_movsb_threshold` as the override.

## The change (measurement)
1. On each booked timing host with ERMS (`ops timing-book`), sweep `memcpy` and `memset` at 512 B to 1 MiB (powers of
   two and 1.5x steps) under thresholds 512 / 1,280 / 2,048 / 4,096 / never (the tunable), same-host ratios, interleaved
   rounds (docs/benchmarks.md timing recipe).
2. Per class, the best threshold and its gain over 1,280 on the rows in the size band workloads actually use (the
   per-call size histograms of `validation/wl_percall`, or the bench rows).
Decision rule: a class gets its own table entry only if it beats 1,280 by at least 5 % on such a row with no row
worse; otherwise the single threshold stays and the result is recorded in the saturation register.
JOBS: counts (timing on booked hosts).
