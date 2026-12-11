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

## Next step
Read the counts job (`ebc-phase-attribute-counts`): the `diff` of cluster members (base vs head) should be
empty apart from section-name order, and startup-pair must not say WORSE. If a fault row moved, adjust
the tier order in crates/kernel/src/phase.rs (ranks) rather than per-static.
