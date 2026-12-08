# LOCALE-ARCHIVE-LOAD-COST: handoff (leg 2 -> leg 3)

Branch task/locale-archive-load-cost, base origin/next 3c03c210b. Role mei:~/w/s2 (sync with
~/src/liella-ops/tools/sync_role.sh --story LOCALE-ARCHIVE-LOAD-COST --base origin/next <worktree> mei s2; job labels must
start `locale-archive-load-cost-`). Mei scratch: ~/work/locale-archive-load-cost/ (run.sh <dir holding target/niji> <work>
<tag> + summ.py < log = median-of-3 table; A/ = after build, B/ -> base-niji; cp/ = COPY-vs-none probe copyprobe.sh).

## Done (leg 2; commits e52b9f08d, 84b99b346, d56bc5ec6 on top of leg 1's c5dfa6e92)
- Scope item 1 (coordinator note, #9314): the six dlvsym lookups are gone. ld.so notes, in the COPY arm of
  crates/ld/src/reloc.rs (`noted_copy`, `NOTED_COPIES`, `Image::noted_copy`), a program COPY of a __ctype_* object whose
  reference names GLIBC_2.2.5 and size >= 8 (size check, then a 7-byte prefix, then exact name). ProcImage keeps it in
  CTYPE_COPIES (crates/boundary/src/ld/image.rs); StartInfo.ctype_copies (crates/rt/src/start.rs) passes its address (0:
  none); runtime.rs copies the 6 words into locale::LOADER_CTYPE_COPIES only when non-zero; publish_global passes them;
  the generated niji_compat_ctype_store (xtask/src/compat_objects.rs -> compat_aliases.S) writes 0's object as libc's own
  through a local label. dlerr::keeping removed (no caller). D-5.13 amended (records + regenerated plan view).
- Probe (mei cp/): non-PIE (6 COPY) and -fPIC PIE (6 GLOB_DAT), C.UTF-8 / en_US.UTF-8 / pending dlerror: libniji ==
  glibc in all 6 runs, new == base build output (static program included).
- Tests: reloc_notes_the_programs_copy_of_the_legacy_ctype_objects (crates/ld/tests/reloc.rs); conformance
  s05_ctype_legacy_objects_got.c (no COPY) added to legacy_ctype_objects_give_an_old_binary_the_c_tables. Both green
  at 84b99b346 (jobs l2t2, l2t4); clippy green there; static's unsafe-audit was red (slice in locale.rs), fixed in d56bc5ec6.
- Counts at e52b9f08d (median of 3, mei, libniji; base -> after), setlocale(LC_ALL,"en_US.UTF-8") instr/faults/RSS kB/VSZ
  kB/syscalls: archive r1 122514/47/2888/15316/21 -> 55576/28/2696/14768/14; r5, r20 the same shape (55.6k/28);
  per-directory 214634/60/3056/15252/78 -> 149929/41/2844/14704/71. ls en_US r1 1059353/223 -> 948770/198; sort en_US r1
  4005680/310 -> 3891351/286. REGRESSION seen there: ls LANG=C 787932 -> 788248 (+316, the name scan per COPY), fixed in
  84b99b346 by the size + prefix reject; NOT yet re-measured.

## Running at hand-over (started on d56bc5ec6, tree fc1386a62db2)
- locale-archive-load-cost-plants3: cargo xtask plants handoff/LOCALE-ARCHIVE-LOAD-COST-plants.txt (6 plants), --dir
  ~/work/locale-archive-load-cost/plants-l2c.
- locale-archive-load-cost-check3: xtask so, recount (tag after-l4 in its log; compare with base-l2 rows in
  ~/logs/locale-archive-load-cost-counts2.log via summ.py), the two tests, clippy, static.

## Exact next step
1. Read both job logs (tail; `grep -E "CAUGHT|SURVIVED|plants:"` for plants). If check3's ls/sort LANG=C rows are not
   <= base-l2's (787932 / 2209330 for r1), find why before anything else.
2. Run the direct-tier gate: `cargo xtask affected --run --base origin/next` via ~/bin/gate 16G under jobrun
   (label locale-archive-load-cost-gate), then `cargo xtask precheck --jobs <labels> --head <sha>`.
3. Leg 1's find_cached change has no plant yet (needs a codeset-mismatch archive case); the hash-probe lookup
   (archive.rs name_hash/slot_at) was not started: report both as remaining unless budget allows.
4. Report: handoff/reports/LOCALE-ARCHIVE-LOAD-COST.json, ops handback-check, hand-back with JOBS:.
