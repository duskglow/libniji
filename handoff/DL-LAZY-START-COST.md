# DL-LAZY-START-COST handoff (leg 6, DL-LAZY-START-COST-4)

Branch task/dl-lazy-start-cost-4 (task/dl-lazy-start-cost-3's history plus leg 6). Merge base with origin/next
567155013. Final head: see `git log -1`. Role keke:~/w/n1 (Zen 1), synced with `--base origin/task/dl-lazy-start-cost-3`.

## Design in force (legs 1-5, unchanged)
- crates/ld/src/reloc.rs: pass 1 is 451aaee3d's code (`pass1` / `pass1_entries`, `const LAZY = false`).
  `relocate_first` decides lazy binding once per object, only after pass 1 failed: `Err(Undefined) if
  binds_lazily(&o)` -> `#[cold] pass1_lazy` (RELA + JMPREL again, not RELR), whose `LAZY = true` copy hands an
  entry's error to `unresolved_slot`. Pass 2: `pass2_walk` + `while let Err(e) = walk { unresolved_slot(..)? }`.
- Leg 5: the LAZY copy tracks `past` (set at its first error, the entry pass 1 stopped on). Before it, a TLS
  descriptor is not written again (keeps the first walk's record); only its lookup is repeated. ld.so `pass1`
  disassembly identical to the base (10100 bytes); start-up counts of legs 2-3 not re-measured.

## Leg 6: review CR-DL-LAZY-START-COST-3-R2's blocker (coordinator: fix only that)
- crates/ld/tests/reloc.rs `reloc_lazy_slot_after_a_tls_descriptor_keeps_its_record` now runs each library twice:
  as linked (GNU ld: descriptor after the unresolved JUMP_SLOT, asserted) and descriptor-first (`tlsdesc_first`).
  As linked, the descriptor holds (0xd0d0, 1) for libgnu (quick arm sets `past`) and libsysv (exact arm). Messages
  name the layout, e.g. `libgnu.so (as linked): ...`. No product code changed.
- Plants: handoff/DL-LAZY-START-COST-4-plants.txt, 9: the three new ones (`quick-past`, `exact-past`,
  `no-past-test`) plus the six earlier model plants re-proved with message patterns for the new labels (over 8:
  the test changed shape; the dlopen plant's test is unchanged and was not re-run). Results appended there.

## Not done (review notes; coordinator: follow-up, not this chain's legs)
Pass 1's stop position is inferred again rather than handed on (`past`); `relocate_first` re-walks even when
`img.lazy_words(i)` will say no (RTLD_NOW, LD_BIND_NOW: a failing load walks twice); pass1_lazy repeats pass1's
set-up; `Relas::just_read` doc and impl block; hot_text_bounds.tsv comment carries a story id and history;
dlopen.rs:842-843 sentence hard to read.

## Exact next step
None if this leg's gate and plants are green. Open from leg 4: the `*`, Skylake-SP and Haswell-EP DYN_START_RATIO
rows are not tightened.
