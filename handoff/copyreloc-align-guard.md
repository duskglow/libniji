# COPYRELOC-ALIGN-GUARD handoff (end of leg 3: complete)

Branch `task/copyreloc-align-guard` (pushed). Role mei:~/w/s1, synced with
`bash ~/src/liella-ops/tools/sync_role.sh --story COPYRELOC-ALIGN-GUARD --base origin/next <worktree> mei s1`.
Decision row D-X.1012 (with numbers).

## Decisions in force
- `xtask/src/so/copyreloc.rs` renames each exported writable object's section in libc.so.6's input to
  `.niji_copy.<name>`. A zero-initialised one goes to `.niji_copy_bss.<name>` unless it is start-up state (input
  section `.data1`, `coldbss::STATE_SECTION`). `RW_FILE_TO_PAGE_END` collects both after `.data1`, sorted by
  alignment then name, aligned to 16 at most. The build check fails by name when a linkable object's program copy
  would be aligned above max(2x natural, 64), or when a writable one lies outside the two sections.
- Why start-up state stays with the file bytes: a program's COPY relocation reads the source before libc writes
  it. A source on an untouched NOBITS page costs a read fault plus a COW fault (leg 2: DYN_TRUE 46). The file part's
  last page is written by libc's own relocations first, so a source there costs nothing.
- An empty `.niji_copy` has no file bytes, so the page-end pad is lost (ld; a HIDDEN symbol assignment does not
  help, tried). libc.so.6 always has copy objects, and `check_copy_objects` runs before the RW tail check, so a
  move that did not happen fails by name. The fragment test links an 8-byte copy object and asserts the empty case
  is a tail that `rw_file_tail_errors` names.

## Numbers (fast, mei, min minor faults of 11; jobs copyreloc-align-guard-head5, -trust3)
- base 29c4045b1: `.bss` 0x30 align 256 (both programs), true 77, stdio 87, ls 132, DYN_TRUE 45.
- head: 0x20 align 8 / 0x30 align 16, 76 / 87 / 131, DYN_TRUE 45 (50 pages; libc page 0x5b8000 1 event).
- trust merge (scratch worktree .scratch/.../trust, branch scratch/copyreloc-trust-merge, never pushed;
  9f068f5a9 merged): 0x20 align 8 / 0x30 align 16, 77 / 86 / 131, DYN_TRUE 45.

## Jobs on the final head
- copyreloc-align-guard-gate4 (precheck, affected --run, xtask test, full-profile so + hot_text_products).
- copyreloc-align-guard-plants5 (4 plants, --cold: 3 CAUGHT, copy-lead-kept WARN-NO-MSG: caught by the build check, its regex pinned "aligned to 256", now any) and copyreloc-align-guard-plants6 (that plant alone, regex loosened: CAUGHT). gate4 green.

## Next step
Done: gate4 green, plants5 + plants6 all caught. Next: landing (nothing left for this story).
