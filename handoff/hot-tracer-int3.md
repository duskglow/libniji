# HOT-TRACER-INT3: the tracer's one-shot set as its own int3 bytes

Branch task/hot-tracer-int3 (base origin/next de737ac7d). Code: tools/hottext/trace_gdb.py (TRACE-INT3 paragraph,
replacing TRACE-BP-POOL); a doc comment in crates/core/tests/hot_text_products.rs; decision row D-27.116. Measured on
keke (EPYC 7551, Zen 1), jobs `hot-tracer-int3-counts-old` (old tracer: build + test-form traces),
`hot-tracer-int3-counts-2` (new tracer, the same + the identity comparison), `hot-tracer-int3-probe-1` (first
test-form check). Job script: counts.sh in ~/work/HOT-TRACER-INT3 on keke (wraps every tracer process via
HOTTEXT_GDB, keys its output by its inputs, compares old against new).

## Mechanism (header of trace_gdb.py)

Each run stops at `starti`, writes 0xcc over the first byte of every one-shot function (the interpreter: after
rebase, its entry counted at that stop, not armed); a stop that is not a gdb BreakpointEvent is the tracer's trap:
check the byte at pc-1 is 0xcc, write it back, pc = pc-1, count. Kept as gdb breakpoints: the per-call entries and
any address `maint info breakpoints` shows gdb holding (3 per static program on keke; they keep one-shot gdb
breakpoints, disabled at their hit). Threads: EVER (all armed in the run) rewinds a pending second trap; a trap at an
unarmed address or a second trap of one thread at one address fails by name. Redirected system call stops: no special
case (the armed byte runs at the resume). Fork: `catch fork`/`catch vfork`; following the child, the parent gets its
bytes back at the fork stop (read back); an unfollowed fork, a vfork, or a follow-child first run with no fork fail.

## Identity (the rule): all byte-identical

Same products (pre-group archive fefb17fd6bc2 in both builds). NIJI_SO_CACHE=0 `cargo xtask so`, old tracer against
new: hot-text.list, hot-text.signatures, probe-text.keys, startup-data.keys, startup-text.keys, ldso.true.names,
ldso.libs3.names identical; every one of the 29 tracer processes (25 regen.sh traces, all with canon_host.sh's
redirection, the two fork-follow ones included, and the 4 interpreter traces) gives identical names output. The 4
test-form traces (HOT_TEXT_CLASSES=host; locale/tool with canon_host.sh's archive redirection; fork following the
child): names and addrs identical.

## Counts (instructions:u, perf stat over gdb and its inferior, keke)

| what | old | new | cut |
|---|---|---|---|
| test-form true / locale / tool / fork | 26.01 / 27.21 / 27.39 / 26.22 G | 1.17 / 1.23 / 1.24 / 1.22 G | 21.6-22.2x |
| build: 25 probe traces (4 classes) | 30-61.7 G each | | 17.0-20.5x each |
| build: 4 interpreter traces | 2.35-2.52 G | about 1.6 G | 1.5x (few hundred functions) |
| build: all 29 tracer processes | 972.0 G | 57.1 G | 17.0x |
| whole `cargo xtask so`, NIJI_SO_CACHE=0 | 3,448.8 G (cold role) | 335.5 G (crates already built) | not comparable: the trace rows are the claim |

Wall on a loaded keke (load ~60 on 60 threads; not a claim): step so/trace-at-build 419.5 s -> 61.6 s, so/total
798.6 s -> 175.1 s (the second build reused compiled crates, so total is not comparable; the trace step is).

## Found (INFORMATIONAL, not changed)

gdb 15.1 reports no fork event in a run after a run that followed a fork child (probed with plain gdb, `run`, no
tracer). So the build's 4-class fork traces (page_faults fork, p_fork) follow the child in the first class run only;
in the other 3 the child runs untraced (with the parent's trap bytes copied, as with gdb breakpoints before; its fate not probed) and the
parent's path is traced. The new tracer keeps that (identity rule). Following the child in every class (for example
a fresh inferior per run) changes the lists: a RULING under GATE-HONEST-METRICS #8133 if wanted.

## Not to redo
The identity proof and the counts above. counts.sh re-runs both (`counts.sh old|new`).

## HOT-TRACER-INT3-2 (continuation, branch task/hot-tracer-int3-2)

The last run's only red (handback-check on 655c3cf5b: plan/07-decisions/s26-29.md, a train-owned view, was edited)
was already fixed at a3f31ed6f (view restored to the merge base, D-27.116 written as records/decisions/D-27/D-27.116.toml).
No code changed in this run. Clippy and `cargo xtask static` on the inherited head: clean (keke, role n1). The gate and
the same 5 plants (handoff/HOT-TRACER-INT3-2-plants.txt, products in /dev/shm/claude/HOT-TRACER-INT3-2/prod on keke)
were rerun on the final head: labels hot-tracer-int3-2-gate, hot-tracer-int3-2-plants. Ruling #10394 applied: keep
identity (the fork child is followed in the first class run only); following it in every class is its own story.

## Exact next step
Land after the gate and plants on the final head are green. Owed (ruling #10394): a separate story that follows the
fork child in every class run, judged by start-up faults and counts.
