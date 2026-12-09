# LD-ELF-VIEW-ONCE: parse and check each object's ELF view once (leg 2 -> refresh)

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

## Change (leg 1: 2 commits)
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


## Leg 2 (commit 79b8d4a2f + plants fix 0146c4ddd)
P measured by `~/work/LD-ELF-VIEW-ONCE/psum.py an-*.txt` (fixed function set; same set for base and new): **base
bare 30,982, ls 74,747** -> rule (half): **bare <= 15.5k, ls <= 37.4k** (the 15.0k/38.0k above came from a looser sum).
| build (job) | bare P / ld.so steps | ls P / ld.so steps |
|---|---|---|
| base | 30,982 / 189,294 | 74,747 / 600,749 |
| new1 = leg 1 (cbt-3) | 19,403 / 175,382 | 47,760 / 567,577 |
| new2 = A+B, no decode (cbt-4, none only) | 17,408 / 173,395 | - |
| new3 = 79b8d4a2f (cbt-5) | RUNNING | RUNNING |
Commit 79b8d4a2f: `Dynamic::seen` (1 byte in the padding: present-bits for INIT/FINI/INIT_ARRAY(SZ)/FINI_ARRAY(SZ)/
PREINIT pair/RPATH/RUNPATH; clear = absent, no walk; `get` 2961 -> 944 bare); `walk()` compares raw tag bytes;
`Elf::image_of_file::<A>()` (image reader of the table `parse` checked, no 2nd `check_table`; `image_spans` now takes
`probe: Elf` from its caller: program path still `from_image`, `image_object` uses `image_of_file`);
`is_image_table` match (IMAGE_TABLES const removed); `image_spans` drops the redundant `mapped()` per span;
`ProgramHeader::decode` reads LE and swaps once (`swapped`, #[cold]) for BE. Tests extended in elf_reader.
Not cut (judged): `program_from_headers` parse + `image_view` check of the program happen only when ld.so runs as a
command (as the traces do); the program's table is read from memory again, so its check stays.
If new3 bare P is still > 15.5k: next cuts are `image_spans` self (~3.7k: ~7 `loads()` header walks per object;
collect the PT_LOADs once), `Elf::dynamic` (1.9k), `check_table` (~750/call: check_phdr).

## Jobs (keke, role ~/w/n3 holds 79b8d4a2f; 0146c4ddd changed only the plants file, NOT synced: role BUSY rc 4)
* ld-elf-view-once-cbt-5: clippy clean; `cargo test -p niji-ld`: 2 dl_find_object_index tests FAILED because the
  gate (started in parallel) rebuilt target/niji under them (cc link of the test program, test line 64); then build
  `new3` and trace none+ls. SUPERSEDED as a test run (the gate covers those tests); use it for the traces.
* ld-elf-view-once-gate (79b8d4a2f): RUNNING (direct tier).
* ld-elf-view-once-plants: SUPERSEDED (REFUSED line 12: ` | ` inside a lit pattern splits fields).
* ld-elf-view-once-plants-2: RUNNING/queued, file `~/work/LD-ELF-VIEW-ONCE/plants.txt` (= committed plants file).
* cbt-1, cbt-2 SUPERSEDED (cbt-2: `cargo clippy -p niji-ld -p niji-boundary` alone fails on boundary dead code
  that is not ours; cbt.sh now runs `cargo xtask clippy`). cbt-3 (new1), cbt-4 (new2) clean, measurement only.

## Exact next steps
1. `ssh keke '~/bin/jobwait ld-elf-view-once-cbt-5'` (ls trace ~25 min after build), then
   `cd ~/work/LD-ELF-VIEW-ONCE; python3 -I psum.py an-new3-none.txt an-new3-ls.txt` against the rule above.
2. Wait gate + plants-2; fix what they find. If dl_find_object_index fails in the gate too, it is real.
3. Counts: `ssh keke '~/bin/jobrun --script ~/work/LD-ELF-VIEW-ONCE/counts2.sh ld-elf-view-once-counts counts base=$W/base new3=$W/new3'`
   (local copy in scratch work/; equal path lengths). No start/dlopen row slower in instructions or faults.
4. Decision record (`ops reserve --story LD-ELF-VIEW-ONCE D-27`, file records/decisions/D-27/D-27.<n>.toml like
   D-27.113): tags noted by the checking pass (slots + seen), table checked once (image_of_file), Object pin kept.
   Release note docs/release-notes.d/LD-ELF-VIEW-ONCE.md if start rows move.
5. Report json, `ops handback-check`, hand-back. JOBS: gate, plants-2, counts. SUPERSEDED as listed above.

## Not to redo
* Base build/traces, new1/new2 traces; the measurement above.
