# LOADER-STACK-DEPTH handoff

Branch `task/loader-stack-depth` (from next `6b761cb1e`). Story: DYN-START-FAULTS E3/F3, the loader's start
touched 5 stack pages under the exec page.

## What was found (step 1)

Tool: our own ld.so's prologues (`objdump -d` of `target/niji/ld-linux-x86-64.so.2`, frame = pushes + every
`sub $N,%rsp` of the unrolled probe + return address; script `frames.py`, scratch, not committed), and
`perf record -e page-faults -d` with ASLR off for the stack pages each start touches and the code touching them.
Frames over 1 KiB on the start path at the base:

| frame | bytes | what fills it |
|---|---|---|
| `ld::link::link` | 9184 | 16-entry inline tables: objs 3696 (Obj 216 B), requester chain 840, edges (32) 552, parent/paths/maps/vmaps/ids/phdrs 160-296 each, `Found` 144, path store 136 |
| `ld::link::finish` | 5152 | hooks 1112, TLS mods 704, the one-view table 616, placed 432, global/biases 160 each |
| `search::search` | 8480 | `PathBuf` (4104) and more; bare-name searches only (not on the kit programs' path: their libc is named by path) |
| `search::dirs` | 4320 | `PathBuf` |
| `image::read_cache` | 4192 | `PathBuf` (cache path) |
| `reloc::pass1` | 2384 | not examined |
| `reloc::fill_wants` | 2048 | not examined |
| `run_init` (initfini) | small | order 160, walk 432 inline tables |

Stack touchers at the base (ls, en): `link` 2 pages (its probes), `image_spans` 1, `rendezvous_start` 1,
`fill_wants` 1. The initialisers ran beneath `link` + `finish` (about 14 KiB).

## Decision in force

`Table::at_start` (table.rs): a start-time table with no inline room grows in the loader's scratch arena
(`ARENA_FIRST` = 4 entries, then doubling; a mapping once the arena is full, as before; arena ranges never
unmapped). Used by `link`, `finish` and `run_init`; `link`'s requester chain is made once and cleared per search.
Reserving 16 entries of arena per table instead was rejected before coding: the used prefixes would spread
over 2-3 arena pages, moving the faults instead of removing them.

## Results

See the report json and the counts job log. Stack pages: 5 to 3 on ls, sed, bash and gawk (en). Total faults
moved little, because the arena takes 1 (ls) to 2 (gawk) pages more: tables of a start with more than 4 objects
regrow, and the abandoned ranges stay touched.

## Next (not done)

* Arena packing: one record per object instead of ~14 parallel tables (AoS), or `ARENA_FIRST` sized by the
  program's `DT_NEEDED` count, would remove the regrowth pages (gawk +2 arena).
* `search::search` / `dirs` / `read_cache` each carry a 4 KiB `PathBuf`: a distribution's bare-name start
  goes `link` 3.5K + search 8.5K + dirs 4.3K deep. One shared path buffer (in the arena or passed down) is the
  next step; measure on a distro-linked program (the kits name libc by path, so they never search).
* `finish` is still 4.0 KiB (inlined helpers); `pass1`/`fill_wants` 2.3K/2.0K not examined.
