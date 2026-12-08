# CI-INSTR-NIJI-ONLY-COUNTS: the CI instruction check counts only the libniji side

Kind: tooling (xtask)
Size: S
Premise: `bench/counters` takes 624-627 s per train on the instr host (logs `ci-instr-9ee980d0d-*`,
`ci-instr-c356487b9-*`): 3 counted runs per side per bench. The instruction limits (`bench/instr_limits.tsv`) bound
libniji only. The glibc side feeds the informational ratio columns, and the merge bench prints them too. On the
Skylake-SP host one counted run of cbench_hot takes libniji 54.6 s and glibc 84.6 s, so glibc is 61% of the counted
time (CI-GATE-TREND-CAUSE).

## The change
A `--niji-only` (or similar) flag for the counted path: no host-side counted runs, ratio columns `-`, limits and
COUNT-SPREAD unchanged. CI uses it (liella-ops `instr_cmd`, the coordinator's change). Alternative, if the ratios must
stay in the CI log: cache the host side keyed by the host binary's hash, the host libc.so.6 hash, the kernel release
and the CPU model.

## Proof
The same limit verdicts on one head with and without the flag. Counters step before/after on the instr host;
expected about -380 s. Plants: a planted over-limit row still fails.

RULING NEEDED (recommend yes): the CI log loses the informational libniji/glibc count ratios.
