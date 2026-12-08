# UNWIND-NO-HANDLER-SKIP (handoff, leg 1 -> leg 2)

Branch `task/unwind-no-handler-skip` (from origin/next d5ddf0e4d), role shiki:~/w/sh1 (Haswell-EP, E5-2697 v3).
Head: 9dc7fb7af (WIP: written, NOT yet compiled: no local toolchain and the role was busy with the job below).

## Decisions in force
* D-22.36 (records/decisions/D-22/D-22.36.toml, reserved id): the design and the libc exception. Coordinator
  answer to challenge #9379 (16:57Z): accepted. Note: the coordinator wrote "a per-thread counter while glob runs";
  leg 1 made it process-wide (`patterns::CALLOUTS`, no thread-block field; only ever more walks): say so in the
  hand-back. The leaf-builtin case (signal handler exiting mid __divti3/__modti3) becomes a normal exit: recorded
  in D-22.36; NO signal-timing test; differences fragment only if a probe of stock shows it differs.
* Evidence (shiki, a recent libc.so.6 build): 5275 FDEs; CIEs zR, zRS, 2x zPR (own guards, 1 FDE each),
  2x zPLR (7 FDEs, all non-null LSDA): glob AltAccess::open/read/stat_with, report, Walk<AltAccess>::list,
  __divti3, __modti3.

## Code (leg 1)
* `crates/rt/src/unwind.rs`: `pub fn object_has_handler(obj, skip)` + `Object::{table_has_handler,
  scan_has_handler, handler_at, record_is_handler}` (after `handler_above`).
* `crates/boundary/src/backtrace.rs`: `HANDLER_OBJECTS` (AtomicU64, key<<1|answer), `Scan`,
  `handler_possible()`, `scan_object` callback (LOADER_ITERATE; skips libc's image by phdr address).
* `crates/boundary/src/cancel.rs` `no_unwinder`: `handler_possible() && handler_on_stack() && ...`.
* `crates/boundary/src/patterns.rs`: `CALLOUTS` counter around glob with errfunc or GLOB_ALTDIRFUNC.
* `crates/rt/tests/unwind.rs`: `handler_skipping` now asserts walk <= object answer on every existing case;
  new `d22_36_object_has_handler` (scan and header-table modes; `handler_frames`, `header_for`, `HDR`).
* `validation/percall/thread_cost.c` (commit 5d2574af3): cases thread_exit_d10, thread_cancel_d0,
  thread_cancel_d10, thread_exit_d10_cleanup (self-check cleanups=10). thread_create_exit = depth 0.

## Jobs
* `unwind-no-handler-skip-pc-before` (shiki): percall dynamic then static on 5d2574af3 (code = base), --base none.
  It builds release products ~/wl/products/5d2574af3...-release (the "before" products). Read its log; its
  numbers are the "before" column. Nothing else run yet.

## Exact next steps
1. Sync (`sync_role.sh ... shiki sh1`; rc 4 = BUSY while that job runs), then a compile/test job:
   `cargo xtask clippy`, `cargo test -p niji-rt --test unwind`, `cargo xtask static`. Fix compile errors
   (likely: imports in backtrace.rs `AtomicU64`/`Release`, `Record` borrow in `record_is_handler`).
2. Product tests (brief): extend `crates/core/tests/forced_unwind_products.rs` (D-22.23's file): (a) plain C
   exit with cleanup handlers (skip taken; handlers run; rc 0); (b) C++ with a destructor (walk/unwind taken,
   destructor runs); (c) plain C that dlopens a `-fexceptions` C library built `-static-libgcc` with a cleanup
   attribute frame, calls into it and exits from there: must still abort with the FATAL message (proves the key
   moved: a stale answer would exit rc 0); (d) dlopen of a C++ library mid-run then exit through its destructor
   frame. Cleanup handlers run in each. "Skip taken" is visible only in counts: percall rows.
3. Percall: `bash validation/wl_percall.sh --base 5d2574af3ba707ef12fe7c531dbace038a0977df --spec
   validation/percall/thread_cost.c .` (dynamic), same with `WL_LINK=static`; 3 runs for the median table
   (dynamic/static x depth 0/10 x exit/cancel). Also count a one-thread process (first exit pays the scan).
4. Bounds: percall has no bound mechanism and `cargo xtask bench` rows are static-only (bench/instr_limits.tsv,
   per CPU). Static exit is not on the changed path. Recommend: RULING NEEDED for dynamic bounds (no
   mechanism), or add cbench_thread static rows as a regression floor. Do not invent a mechanism silently.
5. Plants file (docs/plants.md format) on object_has_handler (e.g. ignore skip, ignore LSDA null, stop table
   early), the key (never invalidate), the callout counter (no increment), no_unwinder (always skip). Run via
   `cargo xtask plants`. Then `cargo xtask affected --run` gate, precheck, report JSON, handback-check.
