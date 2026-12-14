# DL-LAZY-UNRESOLVED-2 handoff (libniji#36, D-27.121; review CR-DL-LAZY-UNRESOLVED-R1)

Branch `task/dl-lazy-unresolved-2` (stacked on `task/dl-lazy-unresolved`, whose handoff is
`handoff/DL-LAZY-UNRESOLVED.md`); code head `a869f8968` (later commits: handoff/ only). Role: shiki `sh3` (Haswell-EP), synced with
`--base origin/task/dl-lazy-unresolved`.

## Done (this leg)

- **Review blocker:** `find_in_state` in `crates/boundary/src/ld/dlopen/dlsym.rs` re-indented by hand (not
  rustfmt: the file was never rustfmt-clean, and rustfmt would rewrite lines next already has). Diff against next
  there: 201 -> 115 lines, equal to the `-w` diff except the two lines whose nesting really changed.
- **Docs:** `docs/architecture.md` says what is provided (RTLD_LAZY: a function no loaded object defines yet is
  looked up at its first call) and what is not (lazy binding of resolvable functions).
- **Probes of the reference (shiki), both now in D-27.121 and pinned in
  `s27_1_c_1_2_rtld_lazy_binds_missing_functions_when_first_called`:**
  - missing lazy call: status 127, no exit handler, no destructor, buffered stdout not written (pipe and file).
    libniji already matched; the test registers a `__cxa_atexit` handler and prints to stdout first, then checks
    stderr exactly and stdout empty.
  - `dlopen(RTLD_NOW)` (with or without `RTLD_GLOBAL`) of an object already open lazily with an unresolved slot:
    the reference LOADS it (first open `RTLD_LAZY` or `RTLD_LAZY|RTLD_GLOBAL`). So the brief's known-limitation
    premise was wrong (challenge #12457, accepted): no limitation note. The test pins the success.
- **AVX-512:** the test passes two `__m512d` arguments across an IFUNC resolver that zeroes zmm0-7, only when
  CPUID has AVX512F and XCR0 has bits 1,2,5,6,7; otherwise `SKIP zmm arguments: ...` (printed by the Rust side).
  No mei role this leg (ruling #12458): the CI train on mei runs it for real; the plant `andl $0xe7 -> $0x7`
  (`perl:` form, as `sse-only-save` in handoff/DL-LAZY-UNRESOLVED-plants.txt) is owed by the coordinator after
  landing. A reference run of the extracted test program on mei was refused (REFUSED in the report): the zmm case
  has not run anywhere yet.

## Decisions in force

- D-27.121 (updated: exit path, reopen with RTLD_NOW, AVX-512 gap). Plan views are train-owned: not regenerated.
- Health note (precheck): dlsym.rs long_lines 2 -> 3 against the stacked base only. The 121-column line
  (`cannot find the thread-local block`) is byte-identical to next's; the re-indent restored it. Not wrapped (churn).

## Jobs (shiki)

- `dl-lazy-unresolved-2-gate`: GREEN on a869f8968 (8 suites incl. niji-ld::dlopen, 672 passed, 0 failed; 1 near-edge WARN).
- `dl-lazy-unresolved-2-plants2` (5c4e292a5): `reopen-now-fails` CAUGHT (1/1).
- SUPERSEDED `dl-lazy-unresolved-2-plants`: its plant (process exit in ld.so) did not build (L14-1): WARN-NO-MSG.
- Diagnosis only: `-lazytest` (link error: `atexit` is in the nonshared part), `-lazytest2` (green).

## Not this leg (DL-20, coordinator files them)

LD_BIND_NOW read once; CPUID save-area size once at start; per-load lazy mode instead of `LAZY_SET`; tests for the
variadic `%al`, `RTLD_LAZY|RTLD_NOW` and the `, version <v>` message. DL-20's binding of pending slots on an
`RTLD_NOW` reopen must keep that open succeeding (the test checks it).

## Next step

Coordinator review round 2, then landing; after landing, one mei plants run of the save-mask plant.
