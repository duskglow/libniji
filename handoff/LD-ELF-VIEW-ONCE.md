# LD-ELF-VIEW-ONCE: parse and check each object's ELF view once (leg 1 -> refresh)

Branch `task/ld-elf-view-once`, stacked on `task/loader-object-record-3` (not landed: sync with
`--base origin/task/loader-object-record-3`). Role keke `~/w/n3` (EPYC 7551, Zen 1). Head: `git log -1`.
Job scripts on keke in `~/work/LD-ELF-VIEW-ONCE/`: `build.sh <label>` (cargo xtask so of the role into `<label>/`),
`trace2.sh <label> [none ls sym]` (gdb single-step of the whole start: `trace2.py` writes pc+sp per step,
`analyze2.py` gives self/inclusive/calls per ld.so function and caller->callee edges; ~1k steps/s: none 3 min,
ls 25 min), `cbt.sh <label>` (clippy niji-ld+boundary, `cargo test -p niji-ld`, build, trace none+ls),
`counts2.sh a=dir b=dir` (perf stat start rows -r 30 alternated twice, dlopen 1..52 -r 5, arena, ld.so sizes;
dirs must have equal path lengths: `base` / `new1`), `arena.sh`, `dlprobe`.
Run with `ssh keke '~/bin/jobrun --script ~/work/LD-ELF-VIEW-ONCE/<s>.sh <label> <kind> [args]' < <local copy>`
(local copies in the run's scratch `work/`; the keke copies are the same).

## Measurement (step 1; base = 1a7bed76b products `~/work/LD-ELF-VIEW-ONCE/base`, job ld-elf-view-once-trace-base)
Exact instructions (gdb single-step, ld.so functions; `an-base-none.txt`, `an-base-ls.txt`):
| | bare start (probe none) | ls --version |
|---|---|---|
| total traced / in ld.so | 192,176 / 189,294 | 648,646 / 600,749 |
| phase P (functions below) | 30.0k | 75.9k |
| `Dynamic::once` | 13,001 (30 calls, 2 objects) | 31,428 (68 calls, 5 objects) |
| `image_spans` self / `image_span_kind_with` | 2,867 / 2,782 (8) | 7,068 / 6,814 (20) |
| `check_table` | 2,875 (4: 2 file parse + 2 from_image) | 6,256 (9) |
| `Tags::scan` / `image_tables` | 1,442 / 1,404 | 3,727 / 3,628 |
| `bytes_from` / `bytes_at` | 1,260 (14) / 1,030 (10) | 3,335 (39) / 2,135 (23) |
| `Elf::dynamic` / `reloc::textrel` | 1,115 / 1,168 | 2,867 / 2,659 |
| others (published_dynamic, find, Zip, Loads::of, hashes, parse) | ~2.6k | ~5.6k |
`Dynamic::once` callers (ls): check_versions 20, fill_wants 16, rela 12, jmprel 11, relr 9: each walks every entry
of the array; per object ~14 full walks, plus Tags::scan and textrel's 2 gets. The plan's P (~47k/~160k) was a
sampled share on an older base (Skylake); the exact figures here are the ones the proof uses.
**Decision rule (set before the fix):** P must fall by at least half on both rows (bare <= 15.0k, ls <= 38.0k), and
no start or dlopen row slower in instructions or faults.

## Change (2 commits)
1. `Dynamic::slots` ([u8; 22], replaces the `soname: u32` note): `Elf::dynamic`'s checking pass notes each loader tag's
   first entry index+1 (0 none, 0x7f = index past 125 -> walk, bit 0x80 = duplicate). `once`/`get`/`soname` read the
   noted entry; duplicates refused as before; `Tags`, `Tags::scan`, `pair_t`, `*_hash_t` removed (`hashes()`,
   `symtab_with(h, count)`, `versym_with_versions(count)`, `Object::build(dynm, style, h)`). `ImageTables` notes the
   changing PT_LOADs once (6 slots, walk past them) so `image_span_kind_with` no longer decodes every header per segment.
2. `Object` stays 0x128 (pin in symbols.rs: views sit in an inline start-up stack table): `Symtab`/`Versym` hold
   `b`/`be` directly (Rd padding), `Symtab` count as `n: u32` + `known: bool`. `Obj` (reloc) is 16 B larger
   (holds a Dynamic; its records are written at adoption only): check arena/faults in the counts.
Tests: `elf_reader` walk cross-checks 8 noted tags against an entry walk on every input; new
`tags_past_the_noted_entries_read_by_walking` (150 filler entries: first value read, far duplicate refused).
Plants file `handoff/LD-ELF-VIEW-ONCE-plants.txt` (5 plants; not run yet).

## Jobs
* ld-elf-view-once-build-base (base products), ld-elf-view-once-trace-base (base traces): done.
* ld-elf-view-once-cbt-1: SUPERSEDED (failed: Object size pin, fixed by commit 2).
* **ld-elf-view-once-cbt-2** (clippy, niji-ld tests, build `new1`, trace none+ls): RUNNING at refresh. Read
  `~/logs/ld-elf-view-once-cbt-2.log` first (clippy errors / test FAILED lines are at its top).

## Exact next steps
1. `ssh keke '~/bin/jobwait ld-elf-view-once-cbt-2'`; fix any clippy/test failure (commit, sync, rerun cbt as -3).
2. Compare P: `an-new1-none.txt` / `an-new1-ls.txt` vs `an-base-*.txt` (grep the function list above; new
   functions `walk_once`/`walk_get`/`image_changes` may appear). Met (bare <= 15.0k, ls <= 38.0k)? If not, the next
   cuts are: `check_table` twice per dependency (open_start's `Elf::parse` of the file head, then `image_spans`'
   `Elf::from_image` of the same table: ~0.7k per object), `image_spans`' repeated `loads()` walks, verdef/verneed
   located 3x per object (`bytes_from` from versym_versions, fill_wants, check_versions).
3. Start in parallel on keke (same synced head): gate `ld-elf-view-once-gate` (`cargo xtask affected --run` per
   developer-flow step 4), plants `ld-elf-view-once-plants` (`cargo xtask plants handoff/LD-ELF-VIEW-ONCE-plants.txt
   --dir /dev/shm/claude/LD-ELF-VIEW-ONCE/plants-1 --timeout 600`), counts `ld-elf-view-once-counts`
   (`counts2.sh base=$W/base new1=$W/new1`). Loader start-up code: developer-flow §9 start-up checks too
   (`cargo xtask test` products step and hot_text_products) or say FULL: the train's.
4. Release note `docs/release-notes.d/LD-ELF-VIEW-ONCE.md` if the start rows move; a decision record via
   `cargo xtask records new decision D-NEW --series D-27 --story LD-ELF-VIEW-ONCE` (dynamic tags noted by the checking
   pass; Object pin kept by flattening Symtab/Versym).
5. Report json + hand-back (JOBS: gate, plants, counts on the final head).

## Not to redo
* Base build and traces (products and an-base-*.txt on keke). The keke slot queue was full for ~14 min at 15:14Z.
