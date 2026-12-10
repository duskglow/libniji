# SPEC-ABI-TABLES-REPRO

Branch task/spec-abi-tables-repro. Premise (spin-up #282) confirmed: `abi_extract.py --layouts-only` did not
reproduce spec/abi/layouts.tsv and enumerators.tsv.

## Difference groups (rerun on mei, reference ldd 2.39-0ubuntu8.9, GCC 13.3)
Before: layouts 436 rows only in the committed table, 221 only in the rerun; enumerators 1068 only committed, 3 only rerun.
- Rows from other probes spliced in by later stories, unknown to the generator: 16 layout types (kernel PPP/ax25/netrom/
  rose/ipx UAPI types, not declared by the installed headers) and 69 `anon` enumeration groups (enum_probe.py).
  -> now layouts-additions.tsv, enumerators-additions.tsv, merged by the generator.
- Rows hand-kept shallower than the probe: _fpstate, _libc_fpstate, group_source_req, La_x86_64_regs (probe adds nested
  members); __SOCKADDR_ARG / __CONST_SOCKADDR_ARG (different member list). Kept as committed (headers output unchanged),
  in the additions file with a reason each.
- Generator bug: Elf32/64_Phdr member `__p_type` (probe) vs `p_type` (programs). Fixed in the generator.
- `__sigset_t`: probed (in TYPES) but never in the committed table. Omitted (OMIT_TYPES), no consumer.
- r_debug RT_* rows: same rows, different place (order only).
After: row sets equal (sorted diff empty), counts equal (3676 / 1471), second run byte-identical. Only change: order of
types (probe order, then additions); layout.rs and appendix_c_layouts.rs regenerated, same line multiset.

## Decisions in force
- Additions merge: a type in layouts-additions.tsv REPLACES the probe's rows of that type in place; new types appended;
  enumerators additions appended. xtask `abi-additions` (static) checks each hand-kept group is present, unchanged.
- No decision row added: a local, testable detail of tooling.

## Open
- Hand-kept shallower rows (_fpstate etc.) could be replaced by the probe's deeper rows if a story wants them: it would
  change generated headers; not done.
- A check that the probe itself still reproduces needs the reference system; not in `static`. Exact rerun:
  `python3 spec/tools/abi_extract.py --layouts-only` on the reference host, then `git diff` must be empty.
- spec/abi/PROVENANCE is train-owned; fragment spec/abi/provenance.d/SPEC-ABI-TABLES-REPRO.txt added.

## Next step
None for the story; land after the gate and plants verdicts.

## Run 2 (SPEC-ABI-TABLES-REPRO-2, branch task/spec-abi-tables-repro-2)
The previous hand-back named job labels that were never started. This run: static clean on the inherited head, plants
file kept as handoff/SPEC-ABI-TABLES-REPRO-plants.txt, gate and plants started under the right labels
(spec-abi-tables-repro-2-gate / -plants). No code change. Nothing else to do.

## Run 3 (SPEC-ABI-TABLES-REPRO-3, same branch family, no code change)
CI red was startup_instr_c 2249 vs limit 2237. Measured on keke (EPYC 7551, Zen 1), `cargo xtask bench --counters-only
--count-runs 5 --only cbench_startup`, median of 5, spread 0%: this head fa1cdae4f: 2236 (glibc 117438); origin/next
47b00a3c1: 2236 (glibc 117437). The branch (tables, generator, xtask only) does not move the row; the red came from another
story in the train (coordinator note). Handed back unchanged. Nothing left to do for the story.
