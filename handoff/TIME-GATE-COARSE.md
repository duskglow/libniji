# TIME-GATE-COARSE: one-second rechecks read the vDSO `time`

Branch `task/time-gate-coarse`; head: see the report (`handoff/reports/TIME-GATE-COARSE.json`).

## Decisions in force
- D-7.27 (supersedes D-7.14): `recheck::now` is the vDSO `time` in seconds (scaled to ns). The TSC gate
  (`TscGate`, `tsc_holds`, `tsc_allow`, gettext memo `memo_tsc`/`memo_allow`) and `Sys::tsc` are removed.
- D-23.6 and D-7.14 text corrected (no TSC gate; D-7.14's cost is on every lookup while `LANGUAGE` is set, 766.5).
- docs/arch-seams.md: the `rdtsc` row is gone; `csys/src/machine/rdtsc.S` and its tracer hook removed in leg 2.

## Comparison (Skylake-SP role host, clock source tsc; instructions:u per call net of loop; ns unbooked)
| option | instr | ns | TSC-off safe | syscall | verdict |
|---|---|---|---|---|---|
| (a) vDSO clock_gettime(MONOTONIC_COARSE) (was in use) | 47 | ~3.3 | yes | no | replaced |
| (b) read current_clocksource ~1/s into a status | 69 + 3 syscalls (~5.7 us/read) | | no: file says nothing of the per-thread PR_SET_TSC flag | yes | rejected |
| (c) vDSO time() | 10 | ~0.8 | yes | no | chosen |
| rdtsc (reference) | 1 | ~6.3 | faults with PR_TSC_SIGSEGV | no | not usable |
| vDSO clock_gettime(MONOTONIC) | 65 | ~15.7 | faults | no | not usable |
| prctl(PR_GET_TSC) | 22 | ~650 | yes | yes (sandboxes kill it) | rejected (TIME-VDSO-NO-PRCTL) |

Per-thread TSC flag: `/proc/thread-self/status` and `/proc/thread-self/stat` are byte-identical with
`PR_TSC_SIGSEGV` set; no file exposes it. The setting is inherited across exec (probed).
Survey (kernel docs, practice): a direct read of the vDSO data page is not an interface; call counters
bound calls not time; a timer/thread costs every process. None beats (c).

## Bench rows (instructions per call, `--compare --counters`, mei, before -> after (glibc))
cbench_time mktime_new_york 851.1 -> 799.1 (1429.6); cbench_opt mktime_new_york 944.6 -> 892.6 (1376.2); gettext_language_steady 765.7 -> 692.6 (443.6); gettext_found 641.5 -> 571.5; gettext_missing 919.8 -> 818.7. All 144 rows: none slower by over 2 except execvp_missing 17414.0 -> 17420.5 (+0.04%, no time or gettext code on that path). Jobs `tgc-base-counts`, `tgc-counts`.

## Not done / next
- Booked Skylake-SP timing (budget): the counts fall and the instruction mix only loses a vDSO call;
  the unbooked probe shows `time` ~0.8 ns against ~3.3 ns for the coarse clock.
- Brief test 2 (a seccomp filter refusing `/sys` and `/proc` opens): seccomp filters see the path
  pointer, not the string, so no filter can refuse by path; the chosen clock opens no file and makes no
  system call (`vdso_clocks_make_no_system_call` refuses `time`; `time_reads_make_no_prctl`). A
  Landlock-based test could restrict paths if still wanted.
- Item 4 (not started): `time()` 82 vs glibc 47, `gettimeofday()` 213 vs 152 instructions (#13141).
- Item 3: `vdso_reads_precise_clocks` now reads `current_clocksource` once (OnceLock) and notes
  why when unreadable; it still maps names (tsc, kvm-clock) to vDSO capability, which only the kernel
  knows; no file exposes the vDSO clock mode.

## What not to redo
- Option (b): the file cannot see the per-thread flag; any TSC read can fault.
