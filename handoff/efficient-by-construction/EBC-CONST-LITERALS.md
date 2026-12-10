# EBC-CONST-LITERALS: literal paths and other constants checked when the program is built

Id: EBC-CONST-LITERALS
Kind: code
Priority: 60
Size: S
Host: -
Model: opus
Effort: medium
BUDGET: 80 tool calls / 150k
Premise: EFFICIENT-BY-CONSTRUCTION pillar 4 (design analysis sections 6, 9). 21 call sites build a `KStr` from a literal at run time (`KStr::from_nul_terminated(b"..\0")`): a NUL scan and a dead error arm on every call. STATIC-MALLOC-PROFILE part L measured one of them at 40-60 instructions per static setlocale process, plus alignment jitter. The prototype `handoff/efficient-by-construction/proto/p4-const-literals.patch` adds `KStr::lit` (a const fn; a malformed literal fails the build) and converts 16 sites to `const { KStr::lit(..) }`. Section 9.1 has its getloadavg and sysconf rows.

## The change
1. Land `KStr::lit` and a `kpath!("/proc/loadavg")` macro that appends the terminator and forces const evaluation. Convert all 21 sites, including the 5 the prototype left (`and_then` chains in users.rs, fmtmsg.rs, nscache.rs, selftest.rs).
2. Look for the same shape elsewhere: run-time constructors or checks applied to literals (locale names compared as text, format plans of fixed formats). Convert or list each in the handoff.

## Enforcement (acceptance criterion: show that the wrong way fails to compile or fails precheck)
- Precheck refuses `from_nul_terminated(b"` (and the other constructors found in step 2) with a literal argument. Extend PRECHECK-WASTE-CHECKS's lint family; do not add a check. Plant it.
- Show that `kpath!` on a literal with an interior NUL fails to compile.

## Acceptance
- getloadavg and `sysconf(_SC_NPROCESSORS_CONF)` no slower (section 9.1 rows), and no `bench/instr_limits.tsv` row slower.
- If the static setlocale start pair row moves, report it (part L).

**JOBS:** gate, plants, counts.
