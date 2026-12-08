# PTHREAD-STACK-RLIMIT-ONCE: handoff (shift 4)

Branch `task/pthread-stack-rlimit-once`, role n1 on keke (EPYC 7551, the CPU of the `startup_instr_c` row).
Head: the commit carrying this note. Merge base with next: c356487b9 (not merged; no merge named by the brief).
Code head 96414e3f0 synced to n1 and tested in shift 4 (results below); the next shift starts at "Next steps".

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

## Evidence (keke)
- Counts (exact, 3 runs): startup_instr_c base 2206, read-at-start branch 2236 (jobs ...-counts-base, ...-counts-branch,
  the latter on 3582cd006 whose start path equals the final one), variant B 2460 (job ...-verify-b).
- chronyd 4.6.1 `-d -F 1 -Q -t 8 -u root -f /dev/null` in `unshare -r` (script keke:~/work/PTHREAD-STACK-RLIMIT-ONCE/
  run_chrony.sh TAG stock|niji, output dirs chrony_<TAG>_<who>): stock runs; base products: "Bad system call", killed
  at prlimit64(RLIMIT_STACK) after "Loaded seccomp filter"; branch (3 legs' code, vDSO variant) rc 0. RE-RUN on final.
- Plants file now 4 plants (vDSO plants removed). Earlier plants-2 (7/7 CAUGHT) and gate (red: rseq test) are SUPERSEDED.

## Sweep (brief item 2), for the hand-back
- RULING NEEDED: drop `uname` from the first pthread_create (stock makes none): vDSO note at start-up measured +254
  instr/process; recommend no (chrony allows uname) unless a cheaper source is found.
- RULING NEEDED (channel #2): pthread_getattr_np makes sched_getscheduler + sched_getparam per call; stock neither.
- INFORMATIONAL (stock same): getattr_np on the initial thread reads /proc/self/maps + prlimit64;
  sysconf(_SC_NPROCESSORS_ONLN) reads /sys/devices/system/cpu/online.
- INFORMATIONAL: startup_instr_c headroom now 1 (2236 vs 2237). Findings posted #4 (static-TLS stack size), #10.

## Shift 4 results (code head 96414e3f0, synced to n1)
- precheck-2 green (label pthread-stack-rlimit-once-precheck-2; the label `-precheck` is an old red run of
  shift 2, records key order, fixed since by 522156195: a reused jobrun label never starts again).
- plants-3: 4/4 CAUGHT, rc 0 (pthread-stack-rlimit-once-plants-3).
- gate-2 RED on ONE test only: hot_text_products init_dynamic_start_system_calls_stay_within_their_bounds
  (DYN-START-RING): empty 25 > 24, three 52 > 51, clock 25 > 24. The only added call is the start-up
  prlimit64(RLIMIT_STACK) (strace of an empty dynamic main, keke:~/work/PTHREAD-STACK-RLIMIT-ONCE/startcalls.sh;
  uname and the first MAP_STACK mapping were already at start-up at the base). Stock also reads RLIMIT_STACK
  once at start. Raising a bound needs a ruling: flagged #9205 (recommend +1 each, as #8983 did for D-3.27).
- The bound edit (25/52/25, comment citing #9205) is prepared in the worktree, NOT committed: commit it only on
  a yes, then add "DYN-START-RING bounds +1 (ruling #9205)" to D-22.31's cost sentence.
- chrony re-run on the gate-2 products: niji rc 0 (all libniji rlimit reads before the filter, none after);
  stock rc 0 (chrony_final_{niji,stock} on keke).
- strace probe (niji_probe.sh final): dynamic and static `plain`: no rlimit call after the start-up marker;
  `setrl`: only the program's own setrlimit, thread still 8388608 (as stock). Static: `uname` on the first
  pthread_create (the RULING NEEDED item above).

## Next steps (in order)
1. Wait for the COORDINATOR NOTE on #9205.
   - yes: commit the bound edit + the D-22.31 cost sentence; push; sync; gate-3 (affected --run); then §9 jobs
     (`cargo xtask test`; `NIJI_FULL_PROFILE=1 cargo xtask so && NIJI_FULL_PROFILE=1 cargo test -p niji --test
     hot_text_products`), diff target/product/release/layout-bins.tsv vs keke:~/work/PTHREAD-STACK-RLIMIT-ONCE/
     base_layout/, counts-final (bench --counters-only --count-runs 3 --only cbench_startup). Plants-3 stays
     valid (no product change) only if handback-check accepts it; otherwise plants-4.
   - no: the design must change (no start-up read): hand back INCOMPLETE naming the ruling, or redesign as it says.
2. Report json, handoff, `ops handback-check`, hand-back (JOBS: precheck-2, plants-3, gate-3, §9 labels,
   counts-final; SUPERSEDED: precheck (old head, red), plants (stopped), plants-2 and gate (vDSO variant),
   verify-b, gate-2 (DYN-START-RING bound, pending ruling #9205)).
