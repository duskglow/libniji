# PTHREAD-STACK-RLIMIT-ONCE: handoff (shift 3 -> 4)

Branch `task/pthread-stack-rlimit-once`, role n1 on keke (EPYC 7551, the CPU of the `startup_instr_c` row).
Head: the commit carrying this note. Merge base with next: c356487b9 (not merged; no merge named by the brief).
NOT yet synced to n1, nor built/tested in this final form: the next shift starts at "Next steps".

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

## Next steps (in order)
1. Sync (`sync_role.sh --story PTHREAD-STACK-RLIMIT-ONCE --base origin/next <worktree> keke n1`), precheck job.
2. Plants: `--dir /dev/shm/claude/PTHREAD-STACK-RLIMIT-ONCE/plants-3`, label pthread-stack-rlimit-once-plants-3.
3. Gate: label pthread-stack-rlimit-once-gate-2 (affected --run). Then §9 job(s): `cargo xtask test`;
   `NIJI_FULL_PROFILE=1 cargo xtask so && NIJI_FULL_PROFILE=1 cargo test -p niji --test hot_text_products`;
   diff target/product/release/layout-bins.tsv vs keke:~/work/PTHREAD-STACK-RLIMIT-ONCE/base_layout/base.release.*.
   Counts on final head (label ...-counts-final). Do not run headers-gen on the role (channel #13).
4. chrony on final products: `sh ~/work/PTHREAD-STACK-RLIMIT-ONCE/run_chrony.sh final niji`.
5. Report json, handoff, `ops handback-check`, hand-back (JOBS: precheck?, plants-3, gate-2, §9 labels, counts-final;
   SUPERSEDED: plants (stopped, old head), plants-2 and gate (vDSO variant; gate red on rseq test), verify-b).
