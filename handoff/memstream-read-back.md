# MEMSTREAM-READ-BACK (libniji#34): handoff

Branch task/memstream-read-back-2 (stacked on task/memstream-read-back, not landed). Role of leg 3
(MEMSTREAM-READ-BACK-2): shiki:~/w/sh3, synced with `--base origin/task/memstream-read-back`.
Plants file handoff/MEMSTREAM-READ-BACK-2-plants.txt. Leg 1-2 plants: handoff/MEMSTREAM-READ-BACK-plants.txt.

## Done (legs 1-2, MEMSTREAM-READ-BACK)
- Probe section `memstream_read_back` in `crates/core/tests/oracle/stdio_diff.c`; expected column is
  the host library (stdio_products.rs diff). Scipy row prints `fread=31`.
- `GrowStream` read cursor (`rd`, `rend`), `Backing::ends_input`, `grow_tell`, relative seeks made
  absolute from ftell, flush extends the data past its end, `*ptr`/`*size` published only at
  fflush/fclose. Test `scipy_messagestream_reads_back`; D-12.14 amended in records/decisions;
  release note docs/release-notes.d/MEMSTREAM-READ-BACK.md.

## Done (leg 3, MEMSTREAM-READ-BACK-2: review CR-MEMSTREAM-READ-BACK-R1 blocking item)
- One decision for a read of nothing: `State::read_backing` (crates/core/src/stream.rs) reads the
  backing and sets the indicator (eof = `back.ends_input()`, err on failure). `State::fill`,
  `State::read`'s direct branch and `read_direct`'s non-descriptor loop all use it; it is the only
  `Backing::read` call in library code. The descriptor fast paths (`read_direct`'s `Kind::Fd` loop,
  the getc front path) keep `eof = true` locally: LOCAL(Kind::Fd only; a descriptor always ends
  input, and those paths skip the `Backing` dispatch on purpose, FREAD-DIRECT).
- Oracle rows: `rb_large` (fread 8192 on empty, 9000 after 100, 20000 after 10000, 8192 after 31;
  each then fputs, fread, rewind, fread: feof never sticks); `rb_mixed` rows without per-step ftell
  (`-` prefix) and an explicit `t` ftell op (review note), `X` 40-byte write.
- The new rows found a second gap: after a read with no seek, a write then a read sees data up to
  the end of the data when that is past `rend` (empty stream: read 0, fputs XY, fread gives XY in
  the reference). Live::read for Grow now stops at `max(rend, len)` capped at `filled`; rows
  `-wrXR`/`-wRXR` tell it apart from "len only while rend is 0".
- `GrowStream::rend` doc corrected (review note).
- stream_engine: `Mem` gains a growing mode (`ends_input` false); `reading_getc_ungetc_eof` checks a
  fill and a direct read for all three outcomes (end of input, growing buffer, failed read).

## Decisions in force
- `*ptr` timing follows the reference (publish at fflush/fclose only); flag #11805 (info).

## Open (review notes not done, not blocking)
- Live::seek Grow `Whence::Cur` returns bytes while Set/End return units (only the engine's
  give-back reaches it today); Live::read Grow returns Ok(n) if the slice lookups fail
  (unreachable); grow_tell runs `run` twice; the huge_files accept row for stdio_compat.rs names
  no split story. INFORMATIONAL: `__freading` right after open_memstream: reference 1, libniji 0.

## Jobs (leg 3, shiki)
- Final: memstream-read-back-2-gate-2, memstream-read-back-2-plants-2 (dir
  /mnt/zram/claude/MEMSTREAM-READ-BACK-2/plants-2).
- SUPERSEDED: memstream-read-back-2-gate and -plants (head 3a1ab8ac9; killed after plant
  read-backing-no-err survived and the engine test was extended).

## Next step
None for this story once the leg-3 jobs are green: hand back COMPLETE.
