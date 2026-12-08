---
order: 3020
---
area: A program's copy of `_r_debug` (an `R_X86_64_COPY` relocation; §27.4)
libniji: The copy is the live rendezvous for that program: the loader writes every later change (`r_map`, `r_state`) to it as well as to `ld.so`'s own, so the program or a debugger reading the copy sees the current list and state. `DT_DEBUG` names `ld.so`'s own, as in the reference. Gain: a program that reads `_r_debug` by name (GNAT's runtime does) sees the loaded objects.
glibc: The copy holds the values at the time of the copy (`r_state` `RT_ADD`); `DT_DEBUG` names `ld.so`'s own (black-box probe P-DL23-1).
decision: D-27.62; COMPAT-35 (a start-time snapshot), registered only: no program is known to depend on the copy staying stale
clauses: `s27_4_c_0`
