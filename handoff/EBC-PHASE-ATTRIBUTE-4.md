# EBC-PHASE-ATTRIBUTE-4: the +62 instructions of the dynamic empty main (full profile)

Branch `task/ebc-phase-attribute-4` (EBC-PHASE-ATTRIBUTE-3's branch plus handoff files; no code change). Head: see
the hand-back. The chain's record: handoff/EBC-PHASE-ATTRIBUTE{,-2,-3}.md (do not redo).

## Result: pure data placement; ruling #11563: accepted, land
Coordinator, 12-12T06:12Z: no cost from the attribute form; placement (a 280-byte zeroed tail instead of 224, which
crosses memset's small path, and one more RELR word). Land; EBC-PHASE-ATTRIBUTE-3 is unheld on this hand-back. The
follow-up below will be briefed once this lands.
Exact per-instruction traces (ptrace single-step, handoff/LD-LOOKUP-RETHINK/kit sstep.c + attr.py + diff.py; ASLR
off, environment LD_LIBRARY_PATH only) of the dynamic empty main, full-profile products, next 4cc39ea72 (base)
against the branch (head): 117331 -> 117393 (+62), each side identical over 2 runs. (The test row reports 117760 ->
117822 with its own environment; same delta.) By object: ld.so +62, libc.so.6 2450 = 2450, program 47 = 47.
Per function (self): niji_machine_fill_sse2 +44, hot::mem::fill_large +16, niji_hot_fill_large +1,
niji_machine_memset -14, reloc::pass1 +15. Full tables: EBC-PHASE-ATTRIBUTE-4/diff-summary.txt.

- +47: ld.so zeroes the tail of libc.so.6's last file-backed RW page (from p_vaddr + p_filesz to the page end).
  The RW segment's file part ends 56 bytes earlier (p_filesz 0x23f20 -> 0x23ee8; `.data1` 0x2f20 -> 0x2ee8), so
  the tail grows 224 -> 280 bytes and memset leaves its small path for fill_large's SSE2 loop.
- +15: the RELR walk in relocation pass 1. The same 1587 relocated addresses; RELR 560 -> 568 bytes (address words
  5 -> 6, bitmap words 65 = 65): one gap between pointers in `.data1` now exceeds one bitmap's 63-word reach.
- `.data1` holds the same 141 objects with the same sizes on both sides (data1.py); 116 of them sit at other offsets
  (the attribute form's link order within the cluster instead of the list's), with 56 fewer padding bytes. Same
  pages, so the page-fault rows stay equal (leg 3).
- No function the attribute form adds, no lost inline, no extra relocation path. Matching base would mean tuning
  the order inside `.data1` until the tail falls back under memset's small path: chasing layout jitter (§9), and
  any later `.data1` change moves the tail again (0..4095 bytes).

Recommendation: land. Follow-up (systemic, to measure): make the tail cost independent of layout, e.g. the products
build extends the RW segment's file part to its page end (zero bytes in the file), so ld.so zeroes nothing; cost up
to 4 KiB of file, gain ~14..250 instructions on every dynamic start.

## Jobs (shiki; the head after them adds only handoff files)
- ebc-phase-attribute-4-trace2 (scratch builds of leg 3): the traces above. ebc-phase-attribute-4-trace: SUPERSEDED
  (LD_LIBRARY_PATH reached the tracer instead of the child).
- ebc-phase-attribute-4-counts: the role's head rebuilt (full profile) against next 4cc39ea72: test row and trace,
  per function (EBC-PHASE-ATTRIBUTE-4/counts.sh). ld.so and libc.so.6 byte-identical to leg 3's head build (same
  sha256), so leg 3's static startup-pair rows (+0) and page-fault rows (equal) hold. Test row 117760 -> 117822;
  trace 117375 -> 117437, the same per-function diff as above (ld.so +62, libc.so.6 2450 = 2450).
- ebc-phase-attribute-4-gate: direct tier, green (docs only: 0 suites, static and policy checks).

## Next step
Nothing on this branch: land EBC-PHASE-ATTRIBUTE-3 when the train passes. Then the follow-up above (its own story).
