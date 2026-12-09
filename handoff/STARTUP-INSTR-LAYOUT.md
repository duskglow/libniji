# STARTUP-INSTR-LAYOUT: is the static start-up count layout-sensitive on Zen 1?

Branch `task/startup-instr-layout` (no code change; this note and the report only). Base `origin/next` a8eb79ebe.

## Answer

The premise does not reproduce. On the Zen 1 host (keke, AMD EPYC 7551) `startup_instr_c` is 2236 for next,
next + task/libm-powl-on-cores and next + task/dyn-start-faults-rest. The static bench program
(`target/niji/bench/cbench_startup`, linked the CI way by `cargo xtask bench --counters-only --niji-only --only
cbench_startup`) is byte-identical in all three trees (md5 f9fb8593...), and so is `libc.a` (md5 a75aed1d...).
Neither branch can move this row:

* LIBM-POWL-ON-CORES changes `libm.so.6` only (it differs between the trees; `libc.a` does not).
* DYN-START-FAULTS-REST changes `crates/boundary/src/ld/entry.rs`. That module is `#[cfg(feature = "ld")]`
  (`crates/boundary/src/lib.rs`: `pub mod ld`), so it is built into `ld-linux-x86-64.so.2` only. Its ld.so differs
  from next's; its `libc.a` and the static bench program do not. The coordinator note's "changes the static start"
  does not hold for this branch: it changes the dynamic loader's start.

The start code's count does not move with layout either: the same tree linked with a never-run text pad
(`cargo xtask startup-pair --base n2 --head n2 --head-pad P`) judged ok at P = 3264 (the premise's text shift),
4096, 12288, 32768 and 65536 bytes. For P = 65536 the base and head programs both count 2236 (bench row, 3 runs
each) and both execute 2220 instructions in an exact single-step trace.

So the reds of trains 1151-1154 (2259, 2249, 2249, 2241) came from a story in those trains that changes `libc.a`
(or the static bench program), not from layout and not from these two branches. Those trains' merge commits
(6556fc0fb, e674fba85, 8b0583da1, c2968ae7d) are not on origin and their story lists are not in the CI logs, so I
could not name it from here.

## Counts (startup_instr_c, user-mode instructions per process)

| tree | bench row Zen 1 (keke) | traced instr | page faults | bench row Haswell (shiki) |
|---|---|---|---|---|
| next a8eb79ebe | 2236 | 2203 | 8 | 2240 (traced 2213) |
| next + libm-powl-on-cores (93fb124e3, local merge) | 2236 | 2203 | 8 | same binary as next |
| next + dyn-start-faults-rest (ad7adadba, local merge) | 2236 | 2203 | 8 | same binary as next |
| next, +64 KiB text pad (startup-pair) | 2236 | 2220* | 8 | not run |

Before = after: no code was changed. "Bench row" is the program's own `ctr` line (min of 5 children), and the
CI-way `counters-cbench_startup.tsv` agrees (2236.0 in all three trees). "Traced" is an exact ptrace single-step
count, exec to exit. The per-function diff of next against each branch is empty (every function equal, total +0).
\* The traced count depends on the exec path string. The trace runs the program by path, not as
`/proc/self/exe` the way the bench does. The 2220 trace used a relative path, the 2203 traces an absolute one.
Within each pair the path was the same. The bench always execs `/proc/self/exe` with a fixed argv and
environment, so this does not move the row. The +10 on Haswell comes from CPU-dependent start code (the same
binary; the trace differs in CPU feature set-up), not from layout.

## Counter facts (probe, no C library: a 20-line assembly program touching N fresh pages)

On both Zen 1 and Haswell, `instructions:u` (exclude_kernel) = instructions executed + 1 per page fault, exactly
(N = 0, 1, 10, 100 pages; 0, 10 or 100 system calls add nothing). An occasional interrupt adds 1 more. So the row
includes the start's page faults (8 now). A layout change that touches one more page moves the row by 1, but that
cannot explain +5..+23.

## Recommendation (for the coordinator / CI)

Before blaming a story for an instruction-limit red on `cbench_startup` static rows, compare its static bench
program (or `libc.a`) with next's. A story whose bench program is byte-identical cannot have moved the row. To find
the real cause of 1151-1154: list those trains' stories, build each one's `libc.a`, and keep only the ones whose
`libc.a` differs from next's. Then run startup-pair on those.

## Not to redo

The three product builds and the bench links exist on keke: `~/w/n2`, `~/w/sil-libm-powl-on-cores`,
`~/w/sil-dyn-start-faults-rest` (each `target/niji`). The scripts are in `/dev/shm/claude/SIL/` on keke:
`cnt.c` (bench-method counter with faults), `trace.c` (single-step), `agg.py` (per-function diff), `p.S` +
`probe.sh` (the fault probe). The sil-* trees can be deleted.

## Next step

None for this story. The coordinator decides whether to re-admit LIBM-POWL-ON-CORES and DYN-START-FAULTS-REST
to a train (this row gives no reason to hold them), and whether to trace trains 1151-1154's stories as above.
