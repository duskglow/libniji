# LD-ELF-VIEW-ONCE: parse and check each object's ELF view once (end of LD-ELF-VIEW-ONCE-2, leg 2)

Branch `task/ld-elf-view-once-2`, restacked (rebase, ruling #9840) on `origin/task/loader-object-record-4`, now in next
(48f6a1879); sync with `--base origin/next`. Code head b5529c31c; 969bec4a4 adds the Copy-span test; later
commits are records and docs. Status: **ready to land** once gate-6 and plants-4 are green (the fault blocker is fixed).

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
* Final head (code b5529c31c + the test commit 969bec4a4): ld-elf-view-once-2-gate-6 and ld-elf-view-once-2-plants-4
  (plants dir /dev/shm/claude/LD-ELF-VIEW-ONCE-2/plants-4); started 21:06Z, about 55 minutes before the deadline.
* ld-elf-view-once-2-cbt-2 (build new2, counts-new2.txt, fdist-new2.raw): the measurement above (code unchanged since).
* SUPERSEDED: gate-5 and plants-3 (head before the test commit; plants-3 had `evo-spans-copy-len` SURVIVED);
  gate, plants (d6afec5d5); clippy-2; gate-2 (bound row, now tightened); gate-3 (ended while queued); gate-4
  (static, D-27.114 body newline, fixed in f3a79336a); plants-2 (past-eight survived; fixed).

## Leg 2 (done): the copy-length plant
crates/ld/tests/dlopen.rs, s27_1_c_1: `libcopy.so` linked with the script fragment
`SECTIONS { .dynstr : { *(.dynstr) } } INSERT AFTER .data;` (ld.bfd; probe `probe3.sh` on keke: .dynstr, .dynsym,
.gnu.version, .gnu.hash all land after .data and both loaders run the program; .rela.dyn stays put). The test
asserts its DT_STRTAB lies in a writable PT_LOAD, links it as DT_NEEDED of PROG (check 32) and opens it by path for
dlsym (check 33, `start_object` reads the image again). The plant's command moved to that test
(handoff/LD-ELF-VIEW-ONCE-2-plants.txt; the new results are appended there when plants-4 ends).

## EXACT NEXT STEP
If gate-6 and plants-4 are green: append plants-4's results to handoff/LD-ELF-VIEW-ONCE-2-plants.txt, commit, run
`ops handback-check LD-ELF-VIEW-ONCE-2 --head <sha> --jobs "keke:ld-elf-view-once-2-gate-6, keke:ld-elf-view-once-2-plants-4, keke:ld-elf-view-once-2-cbt-2"`;
the branch is ready to land. If either is red, read its log first (`~/logs/<label>.log` on keke) and fix the cause.

## Not to redo
The fault trace; fdist and counts of new1/new2; the bare P trace (an-base-none / an-new1-none); the bound rows; the
Copy-span probe.
