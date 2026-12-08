# UNWIND-NO-HANDLER-SKIP (handoff, end of run 1)

Branch `task/unwind-no-handler-skip` (from origin/next d5ddf0e4d), role shiki:~/w/sh1 (Haswell-EP, E5-2697 v3).
Code head: fc2d81321 (later commits: this note, the report, the plants results only).

## What landed on the branch
* D-22.36 (records/decisions/D-22/D-22.36.toml): `cancel::no_unwinder` skips D-22.23's stack walk when
  `backtrace::handler_possible()` says no loaded object can have a frame with unwind work. Per object
  `niji_rt::unwind::object_has_handler` (every FDE a lookup can find: `.eh_frame_hdr` rows, else the
  `.eh_frame` scan); the answer is kept in one word keyed by `dlpi_adds + dlpi_subs`. libc's own image is skipped
  (by its phdr or its base; it has no PT_PHDR). The loader's image (AT_BASE) is scanned with
  `object_has_lsda_handler`: ld.so links its own copy of `niji_machine_once` (zPR, no LSDA), which made every
  exit walk in the first measurement (+700 instr, no skip). `handler_possible` is `#[inline(never)]`: inlined, it
  grew `no_unwinder`'s prologue (+6 instr on every static exit row; disassembly of libc.a before/after).
* glob call-outs: a process-wide counter (`patterns::CALLOUTS`) keeps the walk on while a `glob` with `errfunc` or
  `GLOB_ALTDIRFUNC` runs (the coordinator's #9379 answer said per thread; process-wide needs no thread-block field
  and only ever adds walks).
* Tests: `crates/rt/tests/unwind.rs` (`d22_36_object_has_handler`, the loader variant, and every existing
  `handler_skipping` case asserts walk <= object answer); `crates/core/tests/forced_unwind_products.rs`
  `a_dlopen_of_a_library_with_unwind_work_after_plain_exits` (oracle `forced_unwind_dlopen.c`,
  `forced_unwind_lib.c`, `forced_unwind_lib.cc`): plain exits/cancels before a dlopen; C++ and -fexceptions C
  libraries (RTLD_GLOBAL) unwind, destructor/cleanup + handler run, same text as the reference; -static-libgcc C
  and C++ libraries abort with the D-22.23 FATAL after the dlopen (the key moved), as the reference aborts; a
  thread exiting inside a glob GLOB_ALTDIRFUNC call-out still aborts.
* Differences fragment `docs/differences.d/behaviour/a-thread-exit-inside-a-glob-call-out.md` (ruling #9381).
* Percall rows (validation/percall/thread_cost.c): thread_exit_d10, thread_cancel_d0, thread_cancel_d10,
  thread_exit_d10_cleanup (thread_create_exit = exit at depth 0).

## Measurements (instructions:u per thread life, wl_percall, deterministic, sd 0.00)
| row | glibc | before 5d2574af3 dyn | after dyn | before static | after static |
|---|---|---|---|---|---|
| exit d0 (thread_create_exit) | 9,542 | 31,278 | 5,176 | 1,343 | 1,343 |
| exit d10 | 22,169 | 52,555 | 5,232 | 1,399 | 1,399 |
| cancel d0 | 10,915 | 32,111 | 5,239 | 1,402 | 1,402 |
| cancel d10 | 22,491 | 51,755 | 5,289 | 1,452 | 1,452 |
After = fc2d81321 (job unwind-no-handler-skip-pc-after3; exit d10 with 10 cleanups 87,782 -> 38,963; one percall run
per side, its repetitions sd 0.00, not 3 separate runs). 154c8de6b (inlined): dyn 5,171-5,284, static +6 a row.

## Open questions
* Bounds: percall has no bound mechanism; `bench/instr_limits.tsv` rows are static `cargo xtask bench` rows,
  and static exits are not on the changed path. RULING NEEDED (recommend a percall ceiling mechanism, or accept the
  percall table as the record).
* #9380 (INFORMATIONAL): a C host that dlopens a C++ or -fexceptions library RTLD_LOCAL aborts on an exit
  through its frames (unwinder looked up only with RTLD_DEFAULT); the reference unwinds. Pre-existing.
* #9381/#9382: glob call-out exit: abort without an unwinder, SIGSEGV with libgcc_s loaded (libniji bug,
  pre-existing); follow-up owed.
* The first exit after a dlopen pays the object scan; not measured separately.

## Do not redo
Probes of the reference: shiki ~/work/unwind-no-handler-skip/probe (probe.sh in the run's scratch).
