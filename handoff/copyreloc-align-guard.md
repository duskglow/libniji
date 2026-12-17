# COPYRELOC-ALIGN-GUARD handoff (end of leg 2; continue in a fresh session)

Branch `task/copyreloc-align-guard`, head: `git log -1` (pushed). Role mei:~/w/s1, synced with
`bash ~/src/liella-ops/tools/sync_role.sh --story COPYRELOC-ALIGN-GUARD --base origin/next <worktree> mei s1`
(the script is not executable: call it with `bash`, as rules/developer-flow.md says). Decision row D-X.1012 (written;
numbers still to add).

## Done (do not redo)
- Leg 1: `xtask/src/so/copyreloc.rs` (rename/move/check), `RW_FILE_TO_PAGE_END` with `.niji_copy` (PROGBITS, page end)
  and `.niji_copy_bss`, unit test, 3 plants, D-X.1012. Leg 2 build (head3): 41 objects moved, check holds, the stdio
  program's `.bss` is 0x30 with align 16 (base: align 256); libc file part 3 pages as at base.
- Leg 2 commit 8ee875ce3: `check_copy_objects` now runs before `check_rw_file_page_end` (libc_so.rs), so a skipped
  move fails by name. The plant messages also accept the build check's text.
- Plants run 1 (job copyreloc-align-guard-plants, /mnt/zram/claude/COPYRELOC-ALIGN-GUARD/plants-1): 3 of 3 caught
  (rc != 0). Two were WARN-NO-MSG only because of the message: move-skipped failed on the RW tail check (fixed by the
  order swap), and lead-kept failed in the build check (`program_invocation_short_name ... aligned to 256, limit 64`).
- Measurement tools in scratch (/home/claude/w/.scratch/COPYRELOC-ALIGN-GUARD/measure/; copies on mei
  /mnt/zram/claude/COPYRELOC-ALIGN-GUARD/measure/): `measure.sh <tree> <label>` (libc sections, program `.bss` and
  COPY relocs, min minor faults of page_faults_dyn true / stdio / host ls via the products' ld.so) and
  `fmap.sh <tree> <label> [products dir]` (perf page-fault map: object, page, section, first address, events).
- Base (origin/next 29c4045b1, fast; job copyreloc-align-guard-base2-so, log has both outputs): `.data1` 0x5b5000+0x3000,
  `.bss` 0x5b8000+0x1eb8; page_faults_dyn `.bss` 0x30 align 256; stdio `.bss` 0x30 align 256; minflt true 77, stdio 87,
  ls 132. Harness at base fast: DYN_TRUE 45 of 45 (job copyreloc-align-guard-base-dyntrue).

## OPEN: gate red (job copyreloc-align-guard-gate, head da6d86f2c)
1. `so::tests::rw_page_end_fragment_leaves_the_loader_no_tail_to_zero`: the fixture has no `.niji_copy.*` input, so the
   empty `.niji_copy` (only `. = ALIGN(0x1000)`) does not carry the page-end pad and the file part ends mid-page.
   The real libc always has 41 inputs, but the fragment must hold with none (the plant showed it). Fix the fragment
   so the pad holds when `.niji_copy` is empty. Options: the ALIGN also in `.data1` guarded by
   `SIZEOF(.niji_copy) == 0` (test whether ld allows that forward reference), or a fixture with a copy input plus a
   documented empty-case failure. Keep the test's "no padding of a page-filling .data1" rule.
2. DYN_TRUE fast 46 > 45 (base 45; head 8ee875ce3 46, job copyreloc-align-guard-head4-fmap). CAUSE CONFIRMED by the
   fault-event maps (fmap.sh, 3 identical runs each): same 50 pages at base and head, but libc's page 0x5b8000
   (`.niji_copy_bss` + `.bss` head; anon 0x7ffff7e58000 = libc base 0x7ffff78a0000 + 0x5b8000) has 2 events at head, 1
   at base. The program's COPY relocation reads a zero-initialised copy object (`__environ`; page_faults_dyn copies
   stdout, __environ, stderr) from the NOBITS page before anything writes it. That is a read fault on the zero page,
   then the start-up write's COW fault. `.niji_copy` (PROGBITS) does not show this: libc's own RELATIVE relocations
   (stdout, stderr, stdin, `_IO_2_1_*` words) write its page before the program's copies read it (0x5b7000: 1 event).
   FIX DIRECTION: a copy source must lie on a page that libc's relocation writes before the program's COPY
   relocations run. Put the small zero-initialised objects (`__environ`, `optarg`, `__progname*`, `__timezone`,
   `__daylight`, `getdate_err`, ...: those a program plausibly copies) in PROGBITS `.niji_copy`. Leave the large ones
   (`_res`, `_res_hconf`, `_nl_domain_bindings`?) NOBITS, then measure. Watch the file part: `.data1` 0x2d18 +
   `.niji_copy` 0x2e0 fill exactly 3 pages now; all 41 in PROGBITS took 4 file pages (leg 1). If the small set spills
   a page, measure whether faults move (DYN_TRUE 45 is the rule; file size is second). Measure with fmap.sh (events
   column; its `first` value for anon pages is wrong, ignore it) plus the harness test.

## Then
- Gate (one job): `cargo xtask precheck && cargo xtask affected --run && cargo xtask test`, plus the start-up check
  `NIJI_FULL_PROFILE=1 cargo xtask so && NIJI_FULL_PROFILE=1 cargo xtask nextest --test hot_text_products` (§9).
- Plants run 2 (new dir plants-2).
- Brief step 3: measure.sh at base / head / trust merge. The trust merge is a local scratch worktree
  /home/claude/w/.scratch/COPYRELOC-ALIGN-GUARD/trust (branch scratch/copyreloc-trust-merge, never pushed). Sync it to
  s1 and build. DYN_TRUE must stay 45 there. Numbers go into the D-X.1012 body.
- Report json, hand-back.

## Deviations to state in the hand-back (from leg 1)
- The alignment is capped by construction, so the offsets are not pinned. The plant is "move skipped" (fails by name),
  not "pad before the objects". Check limit: max(2x natural, 64). List: the `so: 41 copy-relocatable objects` line.
- `ls`: no libniji-linked `ls` exists on the role. measure.sh runs the host's glibc-linked /bin/ls through the
  products' ld.so: its `.bss` is fixed by its own link, so it shows the libc side only.
