# DYN-START-INSTR-PROFILE: why gzip, gawk and bash start dearer dynamically than with glibc, and the first cut

Id: DYN-START-INSTR-PROFILE
Kind: code
Priority: 72
Size: M
Host: -
Stacks-on: next
Model: opus
Effort: high
BUDGET: 150 tool calls / 260k

Premise: goal P2, start-up first. Per-start instructions:u, `<prog> --version`, nightly 12-10 02:30Z (next
611a2680a, keke Zen 1): gzip 300,174 vs glibc 206,113 (1.456), gawk 799,212 vs 632,284 (1.264), bash 543,612 vs
472,993 (1.149), sort 1.067, tar 1.062, make 1.056, ls 1.042; cut, printf, seq, tr, uniq are at or under glibc.
So the excess is not the fixed loader cost (that is paid by every program, and printf is 0.99): it grows with
something these programs have (more DT_NEEDED objects and symbols: gawk libgmp/libmpfr/libreadline, bash
libtinfo; gzip's is unexplained). A re-measure on current next e0ec02283 was attempted (PERF-GAPS-1210, shiki) and is INVALID for dynamic rows (the libniji loader did not run; handoff/perf-gaps-1210/README.md): re-measure first on keke or mei with `validation/wl_kits.sh`, since LD-ELF-VIEW-ONCE-2 (landed 15:56Z) is not in the nightly.

## The change
1. Profile (perf record -e instructions:u, ASLR off, 200 starts) gzip, gawk and bash, libniji vs glibc, split by
   object and by loader phase (map, relocate, symbol lookup, IFUNC, init). Name the cost per DT_NEEDED object and
   per relocation / symbol lookup. gzip first: few libraries, the largest ratio.
2. Write the attribution (docs/plans/DYN-START-INSTR-PROFILE.md) and implement the largest cut that the profile
   proves, if it is local to the loader's lookup or relocation path; otherwise stop at the attribution with ranked
   follow-up briefs.

Decision rule: a cut ships only if gzip, gawk or bash per-start instructions drop by >= 2% and no start-up row
rises. The profile's split must add up to the measured per-start total within 3%.
Bar: 0 regression on every start-up row (empty main, clock_gettime, 3 libs, the 18 `--version` programs) in
instructions and faults; per-gate dynamic workload count green.

**JOBS:** gate, plants, counts.
