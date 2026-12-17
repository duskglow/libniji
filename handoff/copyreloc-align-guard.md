# COPYRELOC-ALIGN-GUARD handoff (leg 1 of the run; continue in a fresh session)

Branch `task/copyreloc-align-guard`, head: see `git log -1` (pushed). Role: mei:~/w/s1 (sync with
`tools/sync_role.sh --story COPYRELOC-ALIGN-GUARD --base origin/next <worktree> mei s1`). Decision row: D-X.1012 (reserved, written).

## Done
- Probe (mei, /tmp/cr-probe/run.sh): GNU ld and gold give a program's copy the alignment of the library
  object's address CAPPED at the `sh_addralign` of the library section holding it (8-byte object on a page in an
  8-aligned section: program `.bss` aligned 8). lld/mold not installed there.
- `xtask/src/so/copyreloc.rs`: `rename_copy_objects` (by symbol, by section index; new names appended to a copy of
  the section-name table at the file end), `move_copy_objects` (archive), `copy_object_errors` / `check_copy_objects`.
  Wired in `prepare_libc_so_input` (both libc.so.6 links, after `move_relocated_data`) and `check_libc_so`.
- `RW_FILE_TO_PAGE_END` (checks.rs) now: `.data1`, then `.niji_copy` (PROGBITS, ends on the page), then
  `.niji_copy_bss` (NOBITS), each `SORT_BY_ALIGNMENT(SORT_BY_NAME(...))`, alignment at most 16.
- Test `so::tests::copy_objects_keep_program_copies_small_aligned` (extends tests.rs). Plants in
  `handoff/plants/COPYRELOC-ALIGN-GUARD-plants.txt` (3). clippy was clean on the first version (job copyreloc-head2-so).
- First head build (before the NOBITS split): 41 objects moved; check passed (53 linkable objects); `.niji_copy`
  aligned 16; stdio program `.bss` 256-aligned at base -> 16-aligned. BUT `.data1`+`.niji_copy` took 4 file pages
  (base 3) because zero-initialised exports (`_res`, `_IO_2_1_stdin_`, ...) got file bytes: hence the NOBITS split
  (commit c0ca25735 includes it); not yet measured.

## Exact next steps
1. `~/bin/jobwait copyreloc-head3-so` on mei; log `~/logs/copyreloc-align-guard-copyreloc-head3-so.log`: unit test
   result, the `so: ... (D-X.1012)` lines, and the bss.sh output (program `.bss`, COPY relocs, libc sections). Confirm
   `.niji_copy` ends at the page `.data1` ended on at base (base: `.data1` 0x5b5000 size 0x3000, `.bss` at 0x5b8000).
   If the file part still grows a page, look at what the PROGBITS set adds (base .data1 had only ~0x88 bytes headroom).
2. Gate (one job, §9 start-up checks included):
   `cargo xtask precheck`, then `cargo xtask affected --run`, then
   `NIJI_FULL_PROFILE=1 cargo xtask so && NIJI_FULL_PROFILE=1 cargo xtask nextest --test hot_text_products`, then
   `cargo xtask test`. DYN_TRUE_BOUND must stay 45 (base faults: read from a base hot_text_products run if needed).
3. Plants: `cargo xtask plants handoff/plants/COPYRELOC-ALIGN-GUARD-plants.txt --dir /dev/shm/claude/COPYRELOC-ALIGN-GUARD/plants-1 --timeout 900` (mei is Zen 1? check; else /mnt/zram).
4. Brief step 3 (show it): numbers for dynamic `true`, `ls` and the stdio program (`.bss` + faults) at base, head,
   and TRUST-LOCALTIME-FAULTS's head merged onto this branch (a scratch branch on the role, never pushed); add the
   numbers to D-X.1012's body.
5. Report json + hand-back; `ops handback-check`.

## Deviations from the brief to state in the hand-back
- The construction caps the alignment, so offsets need not be pinned. An 8-byte shift before the objects is
  harmless by design. So the plant is "move skipped" (it fails by name: stdout), not "pad before the objects".
- Check limit: max(2x natural, 64), not 2x natural alone. Objects of 1 to 4 bytes in a 16-aligned section can get
  16, and `.rodata` read-only exports (`_IO_wfile_jumps` 32-aligned) stay where they are with .rodata's 64. Each
  wastes under 64 bytes in a program, never a page.
- Exact list (41 moved): see the `so: 41 copy-relocatable objects` line in the build log.
