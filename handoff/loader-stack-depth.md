# LOADER-STACK-DEPTH handoff

Branch `task/loader-stack-depth` (from next `6b761cb1e`). Story: DYN-START-FAULTS E3/F3, the loader's start
touched 5 stack pages under the exec page. Verdict: INCOMPLETE (do not land as is; see Results).

## What was found (step 1)

Tool: our own ld.so's prologues (`objdump -d` of `target/niji/ld-linux-x86-64.so.2`, frame = pushes + every
`sub $N,%rsp` of the unrolled probe + return address; `frames.py`), plus `-Zprint-type-sizes` for the types, and
`perf record -e page-faults -d` with ASLR off for the stack pages each start touches and the code touching
them. Scripts (scratch, not committed): mei:~/work/LOADER-STACK-DEPTH (`frames.py`, `setup.sh`, `counts.sh`,
`run2.sh`). Frames over 1 KiB on the start path at the base:

| frame | bytes | what fills it |
|---|---|---|
| `ld::link::link` | 9184 | 16-entry inline tables: objs 3696 (Obj 216 B), requester chain 840, edges (32) 552, parent/paths/maps/vmaps/ids/phdrs 160-296 each, `Found` 144, path store 136 |
| `ld::link::finish` | 5152 | hooks 1112, TLS mods 704, the one-view table 616, placed 432, global/biases 160 each |
| `search::search` | 8480 | `PathBuf` (4104) and more; bare-name searches only (the kit programs name libc by path, so never search) |
| `search::dirs` | 4320 | `PathBuf` |
| `image::read_cache` | 4192 | `PathBuf` |
| `reloc::pass1` | 2384 | not examined |
| `reloc::fill_wants` | 2048 | not examined |

Stack touchers at the base (ls, en): `link` 2 pages (its probes), `image_spans` 1, `rendezvous_start` 1,
`fill_wants` 1. The initialisers ran beneath `link` + `finish` (about 14 KiB).

## Change on the branch

`Table::at_start` (table.rs): a start-time table with no inline room grows in the loader's scratch arena
(`ARENA_FIRST` = 4 entries, then doubling; a mapping once the arena is full, as before; arena ranges are never
unmapped). Used by `link`, `finish` and `run_init`; `link`'s requester chain is made once and cleared per
search. `link` is now 3456 B and `finish` 3968 B. Reserving 16 entries of arena per table was rejected before
coding: the used prefixes would spread over 2-3 arena pages.

## Results

Counts job `loader-stack-depth-counts` (mei; median of 5; base = merge-base products, head = this branch):

| program | stack pages | faults en | faults C | instr en | instr C |
|---|---|---|---|---|---|
| ls | 5 -> 3 | 99 -> 99 | 79 -> 78 | 341454 -> 342092 | 251662 -> 252293 |
| sed | 5 -> 3 | 101 -> 100 | 80 -> 80 | 422412 -> 423036 | 330067 -> 330688 |
| bash | 5 -> 3 | 123 -> 122 | 103 -> 103 | 504043 -> 504644 | 418150 -> 419527 |
| gawk | 5 -> 3 | 146 -> 147 | 122 -> 123 | 718212 -> 718856 | 594099 -> 595470 |

The stack bar (<= 3) is met. Total faults do not move: the tables take 1 (ls) to 2 (gawk) arena pages
(`Table::reserve` faults; gawk's tables regrow past 4 objects and the abandoned ranges stay touched).
Start-up instructions rise 600-1400 (one arena take per table, ~16 tables, plus regrowth copies), so the
`instr <= next` bar fails. Gate, plants (2/2 caught) and the start-up checks are green.

## Next (exact step)

Give the start ONE arena range for all its per-object tables (one record per object, or one take sized
for every table at once, grown together), so one take replaces ~16 and the used bytes pack onto the page the
views already touch; then re-measure with `run2.sh`. Bare-name starts (distributions): `search::search`,
`dirs` and `read_cache` each carry a 4 KiB `PathBuf` (link 3.5K + search 8.5K + dirs 4.3K deep); one shared
path buffer is the next stack step, measured on a program whose libc is a bare `DT_NEEDED`.
