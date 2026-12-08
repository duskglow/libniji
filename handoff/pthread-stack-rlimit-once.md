# PTHREAD-STACK-RLIMIT-ONCE: handoff (final, shift 4: handed back COMPLETE)

Branch `task/pthread-stack-rlimit-once`, role n1 on keke (EPYC 7551). Code head d1134c357; the hand-back head is
the commit carrying this note (prose only on top). Merge base with next: c356487b9 (not merged).
Nothing is left to do on this story; the RULING NEEDED items below are follow-ups, not blockers.

## Final design (decisions in force)
- D-22.31 (records/decisions/D-22/D-22.31.toml, amends D-22.9; D-22.9 only says "read once at startup (D-22.31)"):
  RLIMIT_STACK read once by both start paths (`thread::read_at_start` beside the heap's D-3.27 reads, runtime.rs);
  lazy read only in a process libniji's start code did not start. `DEFAULT_STACK` in crates/libc-so/startup-state.list.
- `uname` on the first new thread mapping (D-22.9 huge-page check) is UNCHANGED, as base. The vDSO-note variant was
  removed from the branch (files reverted to c356487b9: kernel vdso.rs, kernel_types.rs, sys.rs, rt thread.rs,
  appendix_a_primitives.rs). Why: read lazily it faulted in `heap_meta_products::several_nodes_read_the_node_from_rseq`
  (rseq_node.c unmaps the vDSO, then creates a thread); read at start-up it cost startup_instr_c 2460 (+254 vs base
  2206; kinstr 163588 -> 167642) vs limit 2237. chrony's `-F 1` list allows uname and getrlimit (not prlimit64),
  sys_linux.c "Miscellaneous". The variant's code is in commits 6e5438524/3582cd006/b90c265d5 if a ruling wants it.
- Tests: conformance/c/stack_sandbox.h (filter kills prlimit64/getrlimit/setrlimit, NOT uname now), run by s22_more
  (static) and new s22_stack_sandbox (dynamic, reference too), wired in s22_threads_clauses::s22_2_g_0.
- plan/07-decisions/*.md are train-owned: do not commit records-gen output. Record keys in canonical order.
- Ruling #9205 (coordinator, 12-08, yes): DYN-START-RING bounds +1 each (EMPTY_CALLS 25, THREE_CALLS 52,
  CLOCK_CALLS 25, hot_text_products.rs), recorded in D-22.31 (commit d1134c357). Only new start-up call: the
  prlimit64(RLIMIT_STACK) (strace of an empty dynamic main, keke:~/work/PTHREAD-STACK-RLIMIT-ONCE/startcalls.sh).

## Shift 4 jobs (keke), all on the code of d1134c357
- JOBS: gate-3 (affected --run: 10764 passed, 0 failed; conformance 36/36), plants-4 (4/4 CAUGHT),
  s9-test (`cargo xtask test`: all passes green), s9-full (`NIJI_FULL_PROFILE=1` so + hot_text_products 37/37),
  counts-final (startup_instr_c 2236, limit 2237; kinstr 160577), precheck-3 (with --jobs/--head).
- SUPERSEDED: precheck (shift 2, red, records key order), precheck-2 and plants-3 (green, before the bound commit),
  gate-2 (red only on the DYN-START-RING bound, before ruling #9205), plants (stopped), plants-2 and gate (vDSO
  variant), verify-b (vDSO variant counts), counts-base/counts-branch (earlier heads: base reference 2206 and 2236),
  baseso/so2/so3/chronysrc (build and chrony-source jobs of earlier shifts).
- chrony on the final products: libniji rc 0 (its rlimit reads are all before the filter, none after), stock rc 0.
- strace probe (niji_probe.sh final): no rlimit call after start-up in a default pthread_create (static and
  dynamic); after setrlimit(RLIMIT_STACK, 1 MiB) a new thread still gets 8388608, as the reference.
- Release layout vs base: runtime::start 5159 -> 5303 bytes (+144, the inlined start-up read); bin 0 fits; hot-text
  signatures unchanged.

## Evidence of earlier shifts (keke)
- Counts (exact, 3 runs): startup_instr_c base 2206, read-at-start branch 2236 (jobs ...-counts-base, ...-counts-branch,
  the latter on 3582cd006 whose start path equals the final one), variant B 2460 (job ...-verify-b).
- chronyd 4.6.1 `-d -F 1 -Q -t 8 -u root -f /dev/null` in `unshare -r` (script keke:~/work/PTHREAD-STACK-RLIMIT-ONCE/
  run_chrony.sh TAG stock|niji, output dirs chrony_<TAG>_<who>): stock runs; base products: "Bad system call", killed
  at prlimit64(RLIMIT_STACK) after "Loaded seccomp filter"; branch (3 legs' code, vDSO variant) rc 0. Re-run on final: see above.
- Plants file: handoff/PTHREAD-STACK-RLIMIT-ONCE-plants.txt, 4 plants (vDSO plants removed).

## Sweep (brief item 2), for the hand-back
- RULING NEEDED: drop `uname` from the first pthread_create (stock makes none): vDSO note at start-up measured +254
  instr/process; recommend no (chrony allows uname) unless a cheaper source is found.
- RULING NEEDED (channel #2): pthread_getattr_np makes sched_getscheduler + sched_getparam per call; stock neither.
- INFORMATIONAL (stock same): getattr_np on the initial thread reads /proc/self/maps + prlimit64;
  sysconf(_SC_NPROCESSORS_ONLN) reads /sys/devices/system/cpu/online.
- INFORMATIONAL: startup_instr_c headroom now 1 (2236 vs 2237). Findings posted #4 (static-TLS stack size), #10.
