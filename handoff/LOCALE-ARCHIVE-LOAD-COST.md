# LOCALE-ARCHIVE-LOAD-COST: handoff (leg 3, final)

Branch task/locale-archive-load-cost, base origin/next 3c03c210b, head: see `git log -1` (code head e3d7fa9bf; later
commits are handoff/report only). Role mei:~/w/s2. Mei scratch: ~/work/locale-archive-load-cost/ (run.sh + summ.py =
median-of-3 table; A/ = head build, B/ -> base build, C/ = leg-1-only build c5dfa6e92; rel/ = release-profile base/head).

## What the branch does
1. find_cached (c5dfa6e92, crates/core/src/locale/mod.rs): once the archive record for the requested name is found with
   the requested codeset, the other categories are read straight from it (no new parse + search per category). A record
   that lacks a usable category still takes the full search. Test: locale_data find_cached_answers_every_category_as_find
   (damaged LC_TIME slot case). Plant settled-reads-ctype-slot CAUGHT.
2. The six dlvsym lookups of the legacy ctype objects at the first LC_CTYPE-changing setlocale are gone (D-5.13 amended):
   ld.so notes a program's COPY of a __ctype_* object (GLIBC_2.2.5, size >= 8) while relocating it; the start keeps the
   note's address in one start-up word (locale::LOADER_CTYPE_COPIES); setlocale reads the six words through
   conv::loader_ctype_copies only when the global locale changed. Tests: ld reloc_notes_the_programs_copy_...,
   conformance s05_ctype_legacy_objects(_got).
3. Leg 3 fixes: d56bc5ec6 had made the note a 6-word start-up array -> .data1+.bss start-up bin 12296 > 12288
   (WINDOW-BIN-BYTES broken). 477506d84/fcf976e71 keep one word again (12232, as base) and read the words in conv.rs
   (runtime is feature-gated; conv is in every build and permits the slice category).

## Proof (on fcf976e71)
- check5 (mei): xtask so (13 layout contracts ok; start-up data bins written 6/6 pages, ro 1/1 window, windows per mode
  identical to base), counts, the 4 story tests, clippy, static: green.
- plants5: 7 plants, 7 CAUGHT.
- counts6: base and head counted back to back (median of 3, libniji): see the report json / hand-back table.
- LANG=C ls: fast profile showed ls -l +310..+440 instr (0.04%); bisected to leg 2's boundary edits, but no code ls -l
  runs changed (ls has no COPY, is BIND_NOW, LANG=C leaves the global handle unchanged so publish_global never runs).
  Release profile (fat LTO, 1 CGU; job locale-archive-load-cost-rel, 5 runs each): flat (ls -l empty 1033802 ->
  1033801; ls -l /usr/lib/locale 4718261 -> 4718321, spread ~190). Fast-profile codegen-unit drift (D-X.145).

## Not done (remaining)
- Hash-probe lookup in archive.rs: the archive's name hash function is not in the spec (D.1.6 says a reader may scan);
  deriving it needs a black-box derivation (a spec addition) first. Lookup cost today is the group-skipping scan.
- A codeset-mismatch archive case (record whose LC_CTYPE codeset differs from its name) for a plant on
  settled_category's `Some(true)` match: needs a crafted archive in the locale_data fixture.

## Exact next step (leg 4; run deadline 17:24Z)
1. `ssh mei '~/bin/jobwait locale-archive-load-cost-gate3'` (started 16:04 on e3d7fa9bf, ~60 min). Expected: green except
   heap_meta_products find_over_200000 (fails on base too, job findneed; INFORMATIONAL in the report). Any other red: read it.
2. Sync the branch head (c8a182de6 or later; only handoff/ differs from e3d7fa9bf):
   `bash ~/src/liella-ops/tools/sync_role.sh --story LOCALE-ARCHIVE-LOAD-COST --base origin/next <worktree> mei s2`
   (do not pipe it: a BUSY refusal must stop the next command).
3. ops handback-check (leg 3 got: head RED = role not synced; check5/counts6/plants5 "no tested-content record, not
   judged"; gate3 WAIT). plants5 ran on fcf976e71: e3d7fa9bf changed only an xtask unit test, so plants stand; if the
   precheck insists on a judged plants job, rerun `cargo xtask plants handoff/LOCALE-ARCHIVE-LOAD-COST-plants.txt --dir
   /dev/shm/claude/locale-archive-load-cost/plants6` under jobrun from ~/w/s2 (~19 min).
4. Update head/jobs in handoff/reports/LOCALE-ARCHIVE-LOAD-COST.json (gate3 result), hand back with JOBS:.
Never leave stray runners: killing a gate needs `~/bin/kill-label <label> --kill`, and its `xtask affected` may survive
as an orphan (ppid 1) in ~/w/s2: kill that tree too (leg 3 had to).
The two "Not done" items are follow-up stories.
