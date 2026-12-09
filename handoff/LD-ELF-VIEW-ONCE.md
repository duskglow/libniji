# LD-ELF-VIEW-ONCE: parse and check each object's ELF view once (end of LD-ELF-VIEW-ONCE-2)

Branch `task/ld-elf-view-once-2`, restacked (rebase, ruling #9840) on `origin/task/loader-object-record-4`
(48f6a1879); sync with `--base origin/task/loader-object-record-4` until that lands. Code head 8a880c064; later
commits are records and docs. Status: **ready to land** (ruling #9839's blocker, the extra fault, is fixed).

## What the branch does (decision D-27.114, records/decisions/D-27/D-27.114.toml, items 1-5)
Run 1: `Dynamic::slots`/`seen` noted by `Elf::dynamic`'s one checking pass; `Elf::image_of_file`; `ImageTables`;
`image_spans` walks the headers once (<= 8 PT_LOADs kept); LE-then-swap `ProgramHeader::decode`.
Run 2: `note_of` (one table lookup per entry instead of the slot and seen matches); `Dynamic::slot`/`value_at`/
`once`/`get` inlined; `reloc::Obj` drops its duplicate `Elf` (`Obj::elf()` reads the `Dynamic`'s; -96 B a record).

## The fault (ruling #9839's blocker): found and fixed
perf record of page faults, addresses mapped to ld.so offsets (`~/work/LD-ELF-VIEW-ONCE-2/pfarena.py`, keke): the
start's third `Obj` copy (`niji_machine_move_sse2`) reached `ARENA + 0x1000`, a page base never wrote (records
+16 B each from the slots). After the `Obj` change the arena use is 4,144 B (base 4,384).
Faults, 300 alternated runs (`fdist.sh`): dlsym 142.30 -> 142.58 and 142.23 -> 142.43, setlocale 145.52 -> 145.57,
python3 948.37 -> 947.05 (se ~0.07); 60 traced dlsym runs each: 142.30 -> 142.18, differing only in stack pages
(ASLR) and text fault-around. perf stat -r 30 rows: no row more faults (counts-new2.txt).

## Measurement against record-4 (keke, Zen 1)
Bare start P 27,304 -> 12,894 (52.8%; rule: halved); ld.so 169,744 -> 153,174 traced. Instructions: bare -17.1k
(-4.1%), ls -42.6k (-5.0%), vim -154k, python3 -64k, dlopen-52 -708k (-4.5%). `check_table` not cut (ruling).

## Jobs (keke, role n2)
* ld-elf-view-once-2-gate-2 (8a880c064, direct tier): see the report.
* ld-elf-view-once-2-plants-2 (18 plants, handoff/LD-ELF-VIEW-ONCE-2-plants.txt; `evo-spans-past-eight` now runs
  the dlopen texts test, which opens a ten-PT_LOAD object): see the report.
* SUPERSEDED: gate, plants (head d6afec5d5, killed for the Obj change), clippy-2 (unused variable, fixed).

## Not to redo
The fault trace; fdist and counts of new1/new2; the bare P trace (an-base-none / an-new1-none).
## Next step
None for this story once its jobs are green; it lands with or after loader-object-record-4.
