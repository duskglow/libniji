# PTHREAD-STACK-RLIMIT-ONCE: handoff (shift 2 -> 3)

Branch `task/pthread-stack-rlimit-once`, role n1 on keke (EPYC 7551, the CPU of the `startup_instr_c` row).
Head: the commit carrying this note. Code compiles, products build, all new tests pass on keke.

## Done (do not redo)
- Shift 1 code (6e5438524): `thread::read_at_start()` (RLIMIT_STACK once, both starts in runtime.rs), `default_stack()`
  lazy only without the start code; `no_huge_pages()` takes the kernel version from the vDSO `Linux` note
  (`vdso::linux_version`, `sys::vdso_linux_version`), `uname` only without one.
- Shift 2:
  - `crates/libc-so/startup-state.list`: `niji_boundary::thread::DEFAULT_STACK` declared start-up state. Without it
    `cargo xtask so` failed WINDOW-BIN-BYTES (.data1+.bss 12424 > 12288); with it 12232 bytes, headroom 56, as base.
  - Consumer test: `conformance/c/stack_sandbox.h` (forked child: lower RLIMIT_STACK to half, seccomp filter KILL on
    prlimit64/getrlimit/setrlimit/uname, default-attr threads x2, attr_init and getattr_default_np sizes; a second
    child proves the filter live). Run first thing in `s22_more.c` main (static start, exit 32) and by the new
    `s22_stack_sandbox.c` (dynamic-link mode, LINK-HELPERS dlh_add: runs on the reference AND libniji's ld.so).
    Wired in `s22_threads_clauses::s22_2_g_0`. Both pass on keke (`sh conformance/run.sh s22_more s22_stack_sandbox`).
    New file needs a commit line: `TESTS: s22_stack_sandbox.c: s22_more is static-only; the dynamic start is a
    separate start path (start_under_niji_ld) and this mode also runs the reference`.
  - Tests: `k_vdso` checks `linux_version` major.minor against uname; new `vdso_version_note_is_read_only_when_whole`
    in crates/kernel/tests/kernel_types.rs (synthetic image, 8 damage cases). Pass.
  - Plants file `handoff/PTHREAD-STACK-RLIMIT-ONCE-plants.txt` (7 plants), not run yet.
  - Release note `docs/release-notes.d/PTHREAD-STACK-RLIMIT-ONCE.md`.
- Probe (keke, `niji_probe.sh fix`, scratch work dir): after start-up no prlimit64/uname on thread paths, dynamic and
  static; `setrl` mode: new thread 8388608 after setrlimit(1 MiB) (stock's). Dynamic start: no uname any more.

## Findings to report (not fixed here)
- INFORMATIONAL/finding (post it on the team channel, not yet posted): libniji static programs with static TLS
  report a default thread's stack as 8 MiB + 60 (`pthread_getattr_np`, stack up to the TLS block; `lay.tls -
  lay.guard` in thread.rs ~1192); stock reports 8388608 static and dynamic, libniji dynamic 8388608
  (probe tlsstack.c/sh in scratch). The test tolerates < 1 page over (comment in stack_sandbox.h).
- INFORMATIONAL: libniji's staged `signal.h` and `unistd.h` define `TEMP_FAILURE_RETRY` differently (redefinition
  warning when both are included with `-I target/niji/include`).
- RULING NEEDED (channel post #2): `pthread_getattr_np` makes sched_getscheduler + sched_getparam per call; stock none.
- INFORMATIONAL (stock same): getattr_np on the initial thread reads /proc/self/maps + prlimit64;
  sysconf(_SC_NPROCESSORS_ONLN) reads /sys/devices/system/cpu/online.

## In flight
- Job `pthread-stack-rlimit-once-counts-branch` on keke: `cargo xtask bench --counters-only --count-runs 3 --only
  cbench_startup` in ~/w/n1 (branch tree as of 3582cd006 code; later commits only docs/handoff). Read
  `~/logs/pthread-stack-rlimit-once-counts-branch.log` for `startup_instr_c`.

## Next steps (in order)
1. Read the branch count. Base count: role is not a git checkout, so sync origin/next into n1
   (`git worktree` of origin/next locally, then `sync_role.sh ... <that worktree> keke n1`), run the same bench as job
   `pthread-stack-rlimit-once-counts-base`, then sync the branch back. Expected: static start +1 prlimit64 (D-3.27
   measured ~+40 instr per read); limit 2237 vs base 2235 measured => likely over: RULING NEEDED with numbers
   (do not raise bench/instr_limits.tsv silently). Options to weigh: fold into heap's start read (same prlimit64 call
   path), or accept +1 call.
2. Write `records/decisions/D-22/D-22.31.toml` (story, date, amends D-22.9, tests, evidence above + numbers); amend
   D-22.9's "whose `uname` release" -> vDSO note (uname without one). `cargo xtask records-gen` regenerates
   plan/07-decisions/s22-threads.md (never edit it).
3. Squash-free: commit with TESTS: line; push; sync; `cargo xtask precheck`; start plants
   (`cargo xtask plants handoff/PTHREAD-STACK-RLIMIT-ONCE-plants.txt --dir /dev/shm/claude/PTHREAD-STACK-RLIMIT-ONCE/plants-1 --timeout 600`, job `...-plants`),
   gate (`cargo xtask affected --run`, job `...-gate`), §9 jobs (`cargo xtask test`; `NIJI_FULL_PROFILE=1 cargo xtask so
   && NIJI_FULL_PROFILE=1 cargo test -p niji --test hot_text_products`): DYN-START-RING bounds should hold (+1 -1).
4. chrony: `chrony/src/chronyd.bin` (scratch work dir on keke) is linked against stock; run it under libniji with
   `<products>/ld-linux-x86-64.so.2 --library-path <products> chronyd.bin -d -F 1 -q 'server <name>'` inside
   `unshare -r` (async name resolution creates a thread after the filter); if it cannot run, say why.
5. Post the static-TLS finding; report json; handback-check.
