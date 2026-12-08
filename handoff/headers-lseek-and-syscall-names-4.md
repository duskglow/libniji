# HEADERS-LSEEK-AND-SYSCALL-NAMES-4: startup_instr_c +15 in train 1128 is not this chain's

Branch `task/headers-lseek-and-syscall-names-4`; code head d2a885390 = origin/next d5ddf0e4d + a merge of
`task/headers-lseek-and-syscall-names-3` (7adf9d537) with no other change (coordinator answer #9396: the -4
branch had been cut at next without -3's work). The merged tree equals the tree counted below as "next + -3".

## The counted table

CI train 1128 went red on `cbench_startup/startup_instr_c: 2251.0 > 2237` (bench/instr_limits.tsv, EPYC 7551
row). Each tree: origin/next d5ddf0e4d plus one train branch merged, staged on mei with
`cargo xtask bench --stage <tar> --only cbench_startup` (release products), unpacked on keke (AMD EPYC 7551, the
limit's row) and counted with the CI instr form
`./xtask-bin bench --no-build --staged --counters-only --niji-only --runs 1 --only cbench_startup --time-only cbench_startup`
(3 counted runs, the median; COUNT-SPREAD 0% on every tree).

| tree (merge commit) | startup_instr_c | staged products differing from next's |
|---|---|---|
| origin/next d5ddf0e4d | 2236.0 | - |
| + headers-lseek-and-syscall-names-3 (0976a25e3) | 2236.0 | 4 headers (signal.h, sys/file.h, sys/syscall.h, unistd.h), xtask-bin, the products manifest |
| + headers-forms-followups-2 (c6bf189ce) | 2236.0 | the products manifest only |
| + headers-exported-prototypes-sweep (e1e16a2c6) | 2236.0 | the products manifest only |
| + loader-small-parity e8c174f9e (133278d0d) | **2251.0** | libc.a, libc.so.6, ld.so, libm, cbench_startup itself, ... (16) |

The +15 is LOADER-SMALL-PARITY's alone, and equals the train's 2251. With -3, libc.a, libc.so.6, ld.so and the
cbench_startup binary are byte-identical to next's (sha256 in bench-stage.manifest), so -3 cannot move the
row. Why: `spec/abi/syscalls.tsv` (and `spec/tools/syscall_table.py`) feed only the `SYS_*` macros of
sys/syscall.h and the header checks; the products' system calls come from `csys/syscalls.tsv`
(`cargo xtask csys-gen`), which the chain does not touch. LOADER-SMALL-PARITY changes `Features::detect`
(crates/rt/src/cpu.rs: a CPUID leaf-0 vendor compare) and stores a fifth FEATURES word (crates/boundary/src/cpu.rs),
both on the static start-up path (not root-caused further: not this story's; the coordinator gives it its own fix).

Jobs: mei `headers-lseek-and-syscall-names-4-stage-{next,lsn3,forms2,sweep,lsp}`, keke
`headers-lseek-and-syscall-names-4-count1-{next,lsn3,forms2,sweep,lsp}` (-lsp ends rc 1 by design: its INSTR-REGRESS is the evidence) (counters in
`~/work/HEADERS-LSEEK-AND-SYSCALL-NAMES-4/<variant>/bench-out/` on keke).

## Decisions in force

- No code change: the limit stays 2237; nothing of this chain reaches the start-up.
- -3's decisions stand as in handoff/headers-lseek-and-syscall-names-3.md.

## Proof of the merged head

Direct gate `headers-lseek-and-syscall-names-4-gate1` and the full header check `-hcheck1` on mei (role s1),
then precheck `-pre1`; results in the report.

## Open / next

Nothing open here. Posted: team #44 (finding to next-keeper), flags #9395 (challenge, agreed) and #9396 (ruling:
merge -3 in). Do not redo the counts.
