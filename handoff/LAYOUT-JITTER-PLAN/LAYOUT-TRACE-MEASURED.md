# LAYOUT-TRACE-MEASURED: trace the programs the start-up rows measure, through exit

Kind: code. Size: M. Plan: docs/plans/LAYOUT-JITTER.md design B. Premise: dynamic `true` (DYN_TRUE_BOUND) runs
`__cxa_finalize`, `exit_handlers::finalize` and `fork::forget_dso` outside every bin (3 of its 6 libc.so.6 text
windows, placed by cold-tail member order; LAYOUT-JITTER-PLAN section 1), and ls/sed/bash starts run untraced text.

1. Trace the dynamic probe linked exactly as `dyn_startup_program` links it (crtbeginS/crtendS), through exit.
2. Add a shell-start probe (LOCALE-LAZY-CTYPE-2 `p_shell.c` plus fopen/fileno, statfs, getopt_long, heap growth), tier `tool`.
3. Extend the coverage check: every measured program is in `$work/traced`; plant: drop the exit path from the dynamic trace.
4. Measure per docs/plans/LAYOUT-JITTER.md section 5 (base/head pairs, fault maps, pad sweep 0x10000 + 0 / 4 KiB / 32 KiB).
   Done: no libc text window of dynamic `true` outside the bins; every start-up row equal or lower; tighten rows that drop.
