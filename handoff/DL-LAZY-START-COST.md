# DL-LAZY-START-COST handoff (leg 5, DL-LAZY-START-COST-3)

Branch task/dl-lazy-start-cost-3 (task/dl-lazy-start-cost-2's history plus leg 5). Merge base with origin/next
567155013. Final head: see `git log -1`.

## Design in force (legs 1-4, unchanged)
- crates/ld/src/reloc.rs: pass 1 is 451aaee3d's code (`pass1` / `pass1_entries`, `const LAZY = false`).
  `relocate_first` decides lazy binding once per object, only after pass 1 failed: `Err(Undefined) if
  binds_lazily(&o)` -> `#[cold] pass1_lazy` (RELA + JMPREL again, not RELR), whose `LAZY = true` copy hands an
  entry's error to `unresolved_slot`. Pass 2: `pass2_walk` + `while let Err(e) = walk { unresolved_slot(..)? }`.

## Leg 5: review CR-DL-LAZY-START-COST-2-R1's two blockers
1. TLSDESC (blocking 2): the LAZY copy tracks `past` (set at its first error, which is the entry pass 1's walk
   stopped on). Before it, a TLS descriptor entry is not written again (its dynamic record stays the first
   walk's); only its lookup is repeated, so an undefined TLS variable that was the stopping entry still fails.
   pass1_lazy's comment now states the rule with TLSDESC as the handled case. Hot copy unchanged: ld.so `pass1`
   disassembly (symbol-normalised, 2158 lines, 10100 bytes) is identical to a build with the base reloc.rs
   (Skylake-SP role); `pass1_lazy` grows 0x1212 -> 0x1318 (+262 bytes, cold, never run at start-up). So the
   start-up counts of legs 2-3 (about 160 user instructions under 451aaee3d) still hold; not re-measured.
2. Coverage (blocking 1): crates/ld/tests/reloc.rs `reloc_lazy_slot_after_a_tls_descriptor_keeps_its_record`
   (model): a lazy object whose TLS descriptor (block with no static place) precedes an unresolved JUMP_SLOT
   (JMPREL reordered: GNU ld writes descriptors after the slots), via GNU hash (quick arm) and SysV hash (exact
   arm), then pass 2 over its own IFUNC slot (the resume); one record; an undefined TLS variable first still
   fails. crates/ld/tests/dlopen.rs: LIB_LAZY gains `picked`, its own IFUNC called through its PLT, so pass 2
   resumes past the unresolved slots in the running loader (case 24 `use_picked`).
- Plants: handoff/DL-LAZY-START-COST-3-plants.txt (7: each lazy arm, the TLSDESC skip and its lookup, the pass-2
  resume twice: model and dlopen). Results appended there.
- Health: the accepted `grown_fns pass1_entries` row restated (DL-LAZY-START-COST-3); the long line wrapped.

## Not done (review notes, coordinator: blockers only)
Note 1 (pass 1 restarts rather than resumes; why not in code), note 2 (re-walk also when the image will not bind
lazily: check `img.lazy_words(i)` first), note 3 (pass1_lazy repeats pass1's set-up), note 4 (`Relas::just_read`
doc and impl block), note 5 (hot_text_bounds.tsv comment carries a story id and history).

## Exact next step
None if this leg's gate and plants are green. Open from leg 4: the `*`, Skylake-SP and Haswell-EP DYN_START_RATIO
rows are not tightened.
