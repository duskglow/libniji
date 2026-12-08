---
order: 180
---
area: `$ORIGIN` in a secure-execution process (`AT_SECURE`; §27.1, threat-model rule 2), in `DT_RPATH`, `DT_RUNPATH` and `dlopen` searches
libniji: Expanded only for an object whose directory is exactly one of the compiled-in default directories (x86-64 with prefix `/`: `/lib/x86_64-linux-gnu`, `/usr/lib/x86_64-linux-gnu`, `/lib`, `/usr/lib`; a co-install prefix: its own library directory), a trailing `/` ignored. A subdirectory of a default directory does not count; an element holding `$ORIGIN` of any other object is skipped, and `LD_ORIGIN_PATH` is ignored. Outside secure mode `$ORIGIN` is the object's own directory, unchanged. Gain: security (a user-writable directory below a system one cannot supply code to a set-user-ID program). No compatibility option is registered yet (a ruling is needed, see the hand-back), because the reference's side of the trusted case needs root to place a program and was not observed
glibc: With a program in an untrusted directory the element is not used, for `DT_RUNPATH` and `DT_RPATH` alike (black-box probe, threat model rule 2); the trusted-directory case, including a subdirectory of a default directory, was not observed
decision: D-27.16; rulings #7094, #7190
clauses: `s27_1_c_1_1`; `secure_dlopen_origin_only_trusted`, `secure_dlopen_caller_origin_only_trusted` in `crates/ld/tests/runpath_search.rs`
