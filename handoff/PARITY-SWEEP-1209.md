# PARITY-SWEEP-1209 (findings only)

Branch `task/parity-sweep-1209`, base next f67e895ae. No product change. Proof: `docs/plans/PARITY-SWEEP-1209.md`
(ranking and proposals) and `docs/plans/PARITY-SWEEP-1209-rows.tsv` (all 445 non-libm rows over 1.05x glibc).

## Jobs (the Zen 1 host, the instr and nightly host; all exit 0)
* `parity-sweep-1209-wlkits`: wl_kits on f67e895ae. Static FAIL 3 rows (geomean 0.8125); dynamic FAIL 23 rows
  (geomean 0.8616). printf-loop instructions 1.135 (was 1.837 on 12-08).
* `parity-sweep-1209-percall`: 46 non-libm per-call specs, libniji dynamic.
* `parity-sweep-1209-percall-static`: 12 of them static (the dynamic-call share is 0-2 instructions).
* `parity-sweep-1209-cbench`: `cargo xtask bench --counters-only`, every cbench program but libm (392 counted rows).
* `parity-sweep-1209-kits`: a first, foreground start of the wl_kits job. I ended it with kill-label during the
  product build and restarted it detached as `-wlkits`. Its log is not a result.

## Decisions in force
None new. D-X.141/155/157 and D-22.25 are cited in section 6 of the plan.

## Open questions (for the coordinator)
* Release DYN-START-FAULTS-REST's hold now (plan section 5): faults are now the binding part of the dynamic rule.
* LD-START-TABLE-WALKS' premise (printf-loop start-up) has moved: the `--version` start is at parity, and
  printf-loop's +37k per process is not in the start probe.

## What not to redo
* Thread, strcoll, setlocale-to-locale, time-zone and printf rows are ahead of glibc on f67e895ae.
* Coverage of a row by STDIO-PERF-FOLLOWUPS or LOCALE-SMALL-PARITY was judged from the story name only.

## Next step
Brief the proposals of plan section 4 in rank order (STRING-KERNELS-ZEN1-MID, SYSCALL-WRAPPER-PLAIN-PATH first).
