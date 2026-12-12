# EBC-PHASE-ATTRIBUTE: start-up data placed by phase, on the code (D-X.243)

Branch `task/ebc-phase-attribute` (base next 3a05e4b2b). Head: see the hand-back.

## Done
- `niji_kernel::phase! { startup | first_use(<call>)[, zeroed]; static .. }` (crates/kernel/src/phase.rs) names
  a static's section `.data.niji.phase.<tag>.<module path>::<NAME>` (`.bss.` with `zeroed`). Tags: `start`,
  `use.<rank><call>` (setlocale, io, printf, localtime, setenv, gettext), `so.getopt` (libc.so.6 only).
  C: `NIJI_PHASE_DATA`/`NIJI_PHASE_BSS` (csys/include/niji_csys.h); points.S uses the same names.
- All 173 entries of `crates/libc-so/startup-state.list` (not 166: 153 Rust paths, 20 symbol/section lines)
  moved onto their definitions: 156 Rust statics wrapped by a one-off script (kind zeroed/initialised from
  the fast libc.a's section types), 7 `product_data!` exports (new `phase(..)` arm), 7 C objects in
  runtime.c, 3 assembler flags. The list is deleted; no residual list.
- xtask/src/coldbss.rs collects by name (`phase_of`); order = tier, then tag+path, then section name;
  `xtask so` writes `target/product/<profile>/startup-state.tsv`. The STATE-ORDER products test reads it.
- Enforcement: unsafe audit refuses any `link_section` except the macro's two forms (category `placement`)
  and native's ABI note; `cargo xtask static` refuses `startup-state.list` (RETIRED) and any file directly in
  `crates/libc-so/` other than Cargo.toml. A non-zero value declared `zeroed` fails to compile (LLVM:
  "BSS section .. cannot have non-zero bytes", checked in a scratch crate).

## Decisions in force
- Macro home is niji-kernel: the only crate under every crate that declares state (rt itself has ALONE).
  `forbid(unsafe_code)` crates can use it because that lint skips external-macro expansions (checked);
  rt cannot define it for its own use. A dedicated crate would also work; RULING asked in the hand-back.
- Within a tier the order is now by path, not the old hand order. The first-use events keep the old
  groups' order (setlocale < io < printf < localtime < setenv < gettext). Whether faults moved is
  for the counts job to show (base vs head, both profiles).

## Open
- A static declared without `zeroed` whose value is all zero lands in PROGBITS (data). In `.data1` that
  costs no extra bytes (NOBITS inputs inside it are file bytes anyway), but a first-use one would stay in
  `.data1` instead of `.lbss`. No check yet: the section contents are not read by xtask (Shdr has no data).
- Per-entry reasons from the list's comments were not carried to the code (most were history); D-X.64,
  D-X.224, D-X.226 and git history keep them.

## Measured (keke; base 3a05e4b2b, a clean copy, against head; startup-pair = judged pair)
- Full profile (judged, coordinator #11213): .data1/.lbss hold the same 203 objects (diff empty); startup_instr_c
  2090/2090, printf 60278/60278, setloc 55618/55618, wctype 56097/56097 (+0), kinstr -74 (noise); libc.a: 0 functions
  differ, text 5269829 / data 137076 / bss 764659 in both (job ebc-phase-attribute-counts-full).
  Page faults were not in that job: measured later (mei, full), they regress +1..+3 (startup-only 10 -> 11 trips
  TRUE_RATIO under enforce); see handoff/EBC-PHASE-ATTRIBUTE-2.md.
- Fast profile (not judged): same 197 objects, but startup-pair WORSE: c +8, printf +38, setloc +7, wctype +8; 63
  functions changed size. Explanation unproven: ThinLTO does not import a function that references a local global
  with an explicit section (LLVM cannot rename it). Job ebc-phase-attribute-counts (stopped after fast by set -e).

## Next step
If fast-profile counts ever become judged: carry the phase in the symbol path for local statics instead of a section
(own story; coordinator ruled it out of this branch). A zero-value check for data-declared statics needs section
contents in xtask's Shdr.
