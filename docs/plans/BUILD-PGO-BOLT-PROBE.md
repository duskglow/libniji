# BUILD-PGO-BOLT-PROBE: do PGO, BOLT and per-CPU kernel tuning pay off for libniji?

Planning story (owner 12-10, "7 needs measurement"). Measurement and a recommendation; no product change.

## 0. Decision rule (written and committed before any measurement)

Measured on the shipped profile (`NIJI_FULL_PROFILE=1`, fat LTO), dynamic products, against the same head built
without the candidate. Deterministic columns only: user instructions and page faults (address randomisation off,
each program proved to run under the measured loader). Time is advisory on a build host.

A candidate (PGO, BOLT) is recommended for implementation only if **all** hold:

1. **Gain.** Either the geometric mean of user instructions over the workload rows falls by at least 3 %, or the
   median user instructions per start (`<prog> --version`) fall by at least 3 %, or page faults per start fall by
   at least 1 in the median.
2. **Ratchet.** No workload row's instructions and no program's start-up instructions rise by more than 1 %, and no
   start's page faults rise by more than 1 (the start-up fault bounds are count + 1, D-X.53).
3. **Reproducible.** Two clean builds from the same committed profile are byte-identical (`libc.so.6`, `ld.so`,
   `libc.a`), and nothing at package build time reads the build host (the profile is a file in the tree).
4. **Build cost.** The profile-use (package) build takes at most 25 % longer than today's; the deliberate
   regeneration (instrumented build plus training) fits in 60 minutes on one build host.
5. **Coexists with the layout contracts.** `cargo xtask so`'s own checks (start-up group, windows, contracts) pass
   on the candidate build, or the candidate replaces what they protect with a measured equal or better count.
6. **Clean room.** The profile comes from libniji's own workloads only.

A candidate that passes 1 only on its own training rows (the same workloads) and not on rows it was not trained on
(the per-call bench rows, start-up of programs) is reported as over-fitted and not recommended.

Per-CPU kernel tuning is recommended only if, for one kernel family, a measured per-CPU-class choice beats today's
hand choice by at least 5 % on a row that a workload spends time in, with no row worse, and the choice can be stored
as committed data keyed by CPU class and selected at run time (CPUID), never measured on the package build host.
