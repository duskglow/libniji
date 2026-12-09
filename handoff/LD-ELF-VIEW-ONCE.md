# LD-ELF-VIEW-ONCE: parse and check each object's ELF view once (end of LD-ELF-VIEW-ONCE-2)

Branch `task/ld-elf-view-once-2`, restacked (rebase, ruling #9840) on `origin/task/loader-object-record-4`
(48f6a1879); sync with `--base origin/task/loader-object-record-4` until that lands. Code head b5529c31c; later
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
* GREEN on 4b4a0ca29 (code = b5529c31c): ld-elf-view-once-2-gate-5 (18 suites, 1,411 tests, static ok).
* ld-elf-view-once-2-cbt-2 (build new2, counts-new2.txt, fdist-new2.raw): the measurement above.
* RED: ld-elf-view-once-2-plants-3 (b5529c31c): 16 caught, 1 equivalent, `evo-spans-copy-len` SURVIVED (rc 1):
  handback-check is red on it. Results: handoff/LD-ELF-VIEW-ONCE-2-plants.txt.
* SUPERSEDED: gate, plants (d6afec5d5); clippy-2; gate-2 (bound row, now tightened); gate-3 (ended while queued);
  gate-4 (b5529c31c: static, D-27.114 body had a newline, fixed in f3a79336a); plants-2 (past-eight survived; fixed).

## EXACT NEXT STEP (leg 2 of LD-ELF-VIEW-ONCE-2)
Make `evo-spans-copy-len` caught: a start-time dependency with a Copy span (a table the loader reads lying in a
PT_LOAD that relocation changes; `image_span_kind_with` in crates/ld/src/elf.rs decides). Tried and failed: TEXTREL
(refused by libniji), `-Wl,-N` (segments not page-aligned: refused), `--section-start=.gnu.version=...` into the RW
segment (ld.bfd internal error). Try: in crates/ld/tests/dlopen.rs (s27_1_c_1 test, beside libmany.so) a
`libcopy.so` linked `-nostdlib -fPIC -shared -Wl,--version-script=<V1 { global: *; };>` and `-Wl,-T,<script>`
whose SECTIONS put `.gnu.version`/`.gnu.version_d` after `.data` (with a pointer in `.data`, so an
R_X86_64_RELATIVE changes that segment) and `.dynamic`/`.got` after them; assert in Rust that its versym's segment is
writable; add it as DT_NEEDED of PROG (like libmany.so, `-l:libcopy.so`) and call into it (check 32). Probe first
on keke: `~/work/LD-ELF-VIEW-ONCE-2/probe2.sh` pattern, run under `~/work/LD-ELF-VIEW-ONCE-2/base` and `new2`. Then
sync, plants (whole file, new --dir plants-4) and gate-6 on the new head; commit plants results as
handoff/LD-ELF-VIEW-ONCE-2-plants.txt; update the report json (jobs, head); handback-check; hand back COMPLETE.
If no such object can be made, RULING NEEDED (accept the gap) with the attempts above.

## Not to redo
The fault trace; fdist and counts of new1/new2; the bare P trace (an-base-none / an-new1-none); the bound rows.
