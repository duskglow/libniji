# BUILD-PGO-BOLT-PROBE handoff

Branch `task/build-pgo-bolt-probe` (from origin/next 9b818d928). Planning story: no product change.
Result: `docs/plans/BUILD-PGO-BOLT-PROBE.md` (decision rule committed first, then method, findings, verdict).
Nothing passed the rule, so there are no implementation briefs. One measurement brief for the open per-CPU question:
`handoff/build-pgo-bolt-probe/MEMCPY-CLASS-TABLE.md`. Probe scripts: `handoff/build-pgo-bolt-probe/scripts/` (they ran on keke, in the
story's work directory, where the products, profiles and raw rows still are: `base/`, `pgo1/`, `pgo2/`,
`instr/`, `libc.profdata`, `meas/*.tsv`, `bolt-baseq/`, `bolt-root/` (unpacked trixie `bolt-19`)).

Decisions in force: none new (no D-row: nothing adopted).

Verdict: PGO rejected (start-up -0.22 %, workloads +0.00 %, per call -0.23 % instructions; +3 faults per start, start-up
group 11 -> 13 windows; 13 per-call rows over +1 %; the build fails D-10.68 in libm; reproducible for libc.so.6 /
libc.a / libm.so.6). BOLT not recommended (BOLT 19 crashes instrumenting
libc.so.6; perf2bolt maps 0 % of samples; it replaces rather than coexists with the start-up layout and cannot reach
libc.a). Per-CPU tuning: only as committed per-class data, unmeasured here (no ERMS on keke, timing needs a booking).

What not to redo:
* `-Cprofile-generate` through plain `RUSTFLAGS`: libresolv.so.2 stops `so`; the instrumented libc.so.6 lacks the
  profiling runtime unless `profiler_builtins` is linked in (scripts/instr2.sh's `cc-p` wrapper).
* `--emit-relocs` through `CC`: `so`'s load-time-lookup check misreads it; link twice (scripts/cc-q).
* `llvm-bolt -instrument` (19.x) on libc.so.6: SIGSEGV. `perf2bolt -nl` (with or without `--ignore-build-id`,
  `perf record --buildid-all`): 100 % of samples "out of range". Cause not found.
* keke's slots are shared: a counts job waited 33 min for a slot at 00:44Z.

Open questions: why perf2bolt maps no samples of libniji's libc.so.6 (text mapped normally, perf report attributes
them); why perf recorded no build id for it without `--buildid-all`. Both only matter if BOLT is ever reopened.

Exact next step: owner reads the verdict (plan section 5). If per-CPU tuning is wanted, cut MEMCPY-CLASS-TABLE
(booked timing hosts). PGO and BOLT are closed unless the owner reopens them.
