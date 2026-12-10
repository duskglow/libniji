# PRINTF-LOOP-START: why a dynamic `printf FORMAT ARGS` start costs more than `printf --version`, and the cut

Id: PRINTF-LOOP-START
Kind: code
Priority: 73
Size: S
Host: -
Stacks-on: next
Model: opus
Effort: high
BUDGET: 120 tool calls / 200k

Premise: goal P2, start-up first: shell scripts that run small commands in loops pay the start once per iteration.
Nightly sweep 12-10 02:30Z (next 611a2680a, keke Zen 1): printf-loop (20,000 starts of
`printf "%s %d %x\n" a $i $i` under `sh -c`) is the only dynamic row over 1.10x in instructions:u: 5.97e9 vs glibc
4.37e9 (1.367), about +80k per iteration; static libniji is 0.414. Yet `printf --version` starts at 319,961 vs
glibc 322,867 (0.99), and the table's "dyn at glibc's per-start cost" column is still 1.380: the excess is not the
fixed loader cost that `--version` measures, it is in what a formatting start does (setlocale(LC_ALL, ""), the
first printf, number conversion, exit flush) under the dynamic libc. WL-KITS-RED-CAUSES' G1a (setlocale building
the dlopen state) is gone on current next (`compat_ctype_objects` reads loader-published copies), so the cause
is not known. Not re-measured on current next (handoff/perf-gaps-1210/README.md).

## The change
1. Per start, dynamic libniji vs glibc vs static libniji on keke or mei (where the kit works): `printf --version`
   against `printf "%s %d %x\n" a 12345 12345`, instructions:u and faults, median of 11, ASLR off; then
   perf record -e instructions:u over 200 formatting starts, split by object and function. Name where the extra
   instructions per start go.
2. Cut the largest proven part if it is in libc (one-time initialisation done eagerly, a per-process table built
   where a static one would do, an IFUNC or relocation that only the dynamic build pays).

Decision rule: ship the cut if the formatting start drops by >= 20k instructions:u and printf-loop's dynamic ratio
falls; if the profile shows the excess is loader-side, stop with the attribution and hand it to
DYN-START-INSTR-PROFILE instead of duplicating it.
Bar: 0 regression on every start-up row (empty main, clock_gettime, 3 libs, the 18 `--version` programs) in
instructions and faults; printf per-call bench rows not slower (`cargo xtask bench --compare --counters`).

**JOBS:** gate, plants, counts.
