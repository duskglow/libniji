# LD-ELF-VIEW-ONCE: parse and check each object's ELF view once (end of run 1, leg 3)

Branch `task/ld-elf-view-once`, stacked on `task/loader-object-record-3` (sync with
`--base origin/task/loader-object-record-3`). NOTE: the base now continues as `origin/task/loader-object-record-4`
(merged origin/next, incl. LD-START-TABLE-WALKS-2, same loader files): not merged here (no brief says so).
Code head 37bd745be (the role keke `~/w/n3` holds it); later commits are docs only. Status: **rule not met (narrowly)**.

## What the branch does (decision D-27.114, records/decisions/D-27/D-27.114.toml)
`Dynamic::slots`/`seen` noted by `Elf::dynamic`'s one checking pass (no `Tags`, no per-tag walks);
`Elf::image_of_file` (a dependency's table checked once); `ImageTables` notes the changing PT_LOADs once;
`image_spans` walks the headers once (<= 8 PT_LOADs kept); LE-then-swap `ProgramHeader::decode`. `Object` stays 0x128.

## Measurement (exact, gdb single-step; `~/work/LD-ELF-VIEW-ONCE/psum.py an-*.txt` on keke)
Rule (set before the fix): P halved on both rows (bare <= 15.5k, ls <= 37.4k); no start/dlopen row slower
(instructions or faults).
| build | bare P / ld.so steps | ls P / ld.so steps |
|---|---|---|
| base 1a7bed76b | 30,982 / 189,294 | 74,747 / 600,749 |
| new3 79b8d4a2f | 16,205 / 171,551 | 38,869 / 557,428 |
| new4 37bd745be | 15,948 / 171,294 | cbt-6 ls trace PENDING (`an-new4-ls.txt`) |
Counts base vs new4 (`~/work/LD-ELF-VIEW-ONCE/counts-new4.txt`): instructions fall on every row (bare -18.0k,
ls -43.9k, vim -126.6k, python3 -64.2k, dlopen-52 -666k); faults +1 on probe-locale (146->147) and python3
(972->973) in both rounds, dlopen-16 296->298 (one round). Arena 4,384 -> 4,432 B.

## Open (exact next steps for a next run)
1. Faults: page-fault address trace of probe-locale base vs new4 (as LOADER-OBJECT-RECORD-2 did) — suspects: arena
   +48 B crossing a page, `reloc::Obj` +16 B (holds a `Dynamic`).
2. P cuts left (bare needs ~450, ls ~1.5k): `Elf::dynamic` noting pass (1,115 -> 1,910 bare: `slot_index` +
   `seen_bit` per entry, fold into one lookup), `Dynamic::slot` (71 calls, 893: inline), `check_table` (1,750 / 3),
   `find` (9 calls: rendezvous_start 3, link 2, open_start 2, program_from_headers 2). `image_spans` self (2,612)
   is not its header walks (new4 saved 97): profile it before cutting.
3. Plant `evo-spans-past-eight` (PT_LOADs past eight) is expected to SURVIVE: no test object has more than eight
   PT_LOADs; add a product test (linker script with PHDRS, 9 PT_LOADs) or accept the gap.

## Jobs (keke)
* ld-elf-view-once-gate-2 (37bd745be, direct tier; waits for cbt-6's build marker): PENDING at hand-back.
* ld-elf-view-once-plants-4 (13 plants, `~/work/LD-ELF-VIEW-ONCE/plants.txt` = handoff plants file): PENDING (plants-3 died queued: its ssh session was ended).
  Its results.txt goes to handoff/LD-ELF-VIEW-ONCE-plants.txt.
* ld-elf-view-once-cbt-6 (build new4, none trace, counts, ls trace): ls trace PENDING.
* SUPERSEDED: gate (rc 1: cbt-5's product build ran under its tests in the same role dir: products missing),
  plants, plants-2 (9/10 caught; evo-walk-dup-lost now declared equivalent), cbt-1..5.

## Not to redo
Base/new1/new2/new3 traces and counts-new4; the measurement above.
