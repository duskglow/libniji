# STATIC-MALLOC-INTERNAL (handoff)

Branch `task/static-malloc-internal` (base origin/next 70c0bf170), code head 5fcef20db, final head: the commit adding this line's report. Role keke:~/w/n2.
Ruling in force: #7583 (internal allocations go through a replaced malloc; exceptions only with a documented reason).

## Premise check (probe on next, before the change)
Static program with its own counting malloc/calloc/realloc/free (scratch `probe.c`), reference = host gcc -static,
libniji = libc.a as conformance/run.sh links it. Calls the family sees (malloc/calloc/realloc/free):

| call | reference | libniji before | libniji after |
|---|---|---|---|
| strdup / strndup | 1/0/0/0 each | same | same |
| getline (first line) | 2/0/0/0 | 1/0/1/0 | 1/0/1/0 |
| asprintf | 1/0/0/0 | 1/0/0/0 | 2/0/0/1 (internal scratch now routed) |
| scandir /proc/self (60 entries) | 60/0/4/1 | 0/60/0/0 | 5/60/0/5 |
| realpath(NULL) | 1/0/0/0 | 0/1/0/0 | 5/1/0/5 |
| opendir / closedir | 1 / free 1 | **0 / 0 (private heap)** | 3 / 0 (closedir keeps spares, D-X.156) |
| fopen, fgetc, fclose | 1, 1, free 2 | same | same |

Foreign frees (a library block reaching the program's free): 0 in every column. Results of strdup, getline, asprintf,
scandir and realpath are the program's memory in every column. So caller-owned memory already matched; the library's
own allocations were not routed in a static program (the image-range test answers no when the program's image holds
both families). The premise held.

## Change
* `cargo xtask so` (xtask/src/so.rs `weaken_archive`, `ROUTE_FAMILY`): libc.a's weak malloc, calloc, realloc, free also
  get a strong `__niji_libc_<name>` at the same place.
* csys/src/adapter/runtime.c `niji_link_family_replaced_static`: weak hidden refs to those names; nonzero when any of the
  four symbols differs (0 when the names are absent, e.g. libc.so.6, where it is not called).
* caller_alloc::decide_route_static, called in runtime::start for a static program before initial_thread.
* D-X.156 amended in records/decisions/D-X/D-X.156.toml (the plan/07-decisions view is train-owned); differences fragment drops "a static program (not routed)". The tracked
  docs/differences-from-glibc.md is train-owned (records-gen renders it; untouched here).
* Test: conformance/c/x_internal_alloc_static.c (no spec clause; manual "Replacing malloc").
* Probe binary has no `.got` (D-X.140 kept).

## Not measured / open
* Static start-up cost: one C call, four compares when not replaced (est. ~12-15 instructions per static process).
  Not counted (no counts job run). If the owner wants startup_instr_c unchanged, that is a RULING NEEDED.

## Exact next step
Nothing: gate green (affected: ok), plants 3/3 CAUGHT, precheck green on d91502049. Jobs (keke): static-malloc-internal-gate, static-malloc-internal-plants, static-malloc-internal-probe.
