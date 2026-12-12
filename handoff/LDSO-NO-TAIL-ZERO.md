# LDSO-NO-TAIL-ZERO: ld.so zeroes nothing of libc.so.6 at start-up

Branch `task/ldso-no-tail-zero` (from next b6d808964). Head: see the hand-back. Decision: D-X.252.

## Change
- Both libc.so.6 links add the linker-script fragment `RW_FILE_TO_PAGE_END` (xtask/src/so/checks.rs):
  `.data1 : { *(.data1) . = ALIGN(0x1000); }` inserted after `.data`. `.data1` (the written start-up cluster, the
  last section with file bytes in the RW segment) is padded with zero file bytes to its page end, so `p_vaddr +
  p_filesz` is page-aligned and `.bss` starts the next page. No bytes are added when `.data1` already ends on a page.
- Form chosen: padding inside a real PROGBITS section, not a patched `p_filesz`: strip/objcopy (Debian's dh_strip)
  keep sections and recompute segments from them. A separate pad section with only `. = ALIGN` is NOBITS (probed,
  GNU ld 2.42; `(TYPE = SHT_PROGBITS)` does not change that); `BYTE(0)` + ALIGN costs a whole page when aligned.
- Loaders: libniji's ld.so skips the partial-page store when the file part ends on a page (crates/ld/src/map.rs);
  a page-aligned file part is plain ELF. The reference loader cannot run libniji's libc.so.6 on base or head
  (`_dl_call_libc_early_init: Assertion sym != NULL`), unrelated to this change.
- Build check `check_rw_file_page_end` (in `check_libc_so`, both links): a PT_LOAD with zero fill and file bytes
  must end its file part on a 4 KiB page. Unit test `rw_page_end_fragment_leaves_the_loader_no_tail_to_zero`
  (real links at `.data1` sizes 1, 224, 280, 4095, 4096, 4097, with and without the fragment).

## Numbers (mei, Skylake-SP; base = clean archive of next b6d808964; jobs ldso-no-tail-zero-counts2 / -counts)
Release (NIJI_FULL_PROFILE=1):
- Dynamic empty main row: 117985 -> 117888 (-97). Exact sstep trace: 117556 -> 117459 (-97, identical over 2
  runs), all in ld.so: fill_sse2 -44, niji_machine_memset -17, fill_large -16, map_planned -18, memset -1,
  niji_hot_fill_large -1; libc.so.6 2454 = 2454. The tail memset is gone.
- RW PT_LOAD: p_filesz 0x23ee8 -> 0x24000 (tail 280 -> 0). libc.so.6 file: 20806592 -> 20806872 (+280 bytes).
- Page-fault rows (dynamic startup-only true/locale/tool, short programs, file-system row): equal on both sides.
- startup-pair (static rows, judged pair): +0 on startup_instr_c/printf/setloc/wctype (libc.so.6 not loaded).
Fast profile (job -counts): empty main 129695 -> 129599 (-96); tail 288 -> 0; fault rows equal.

## Open / follow-up
- libm.so.6 keeps a tail: release RW 0x3f7d28 + 0x13e8 ends 0x3f9110, 3824 bytes zeroed by ld.so at every load
  of libm (fast: 3824 too). libm has no `.data1`: its last data section needs the same padding (another story).
- The RELR extra word (EBC-PHASE-ATTRIBUTE-4's +15) is untouched (out of scope).

## Not to redo
Probes of the pad forms (above). Plants: handoff/plants/LDSO-NO-TAIL-ZERO-plants.txt, 2 CAUGHT
(handoff/LDSO-NO-TAIL-ZERO-plants.txt).

## Next step
None on this branch: land.
