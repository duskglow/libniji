# MEMSTREAM-READ-BACK (libniji#34): handoff

Branch task/memstream-read-back. Role mei:~/w/s4. Jobs on mei: memstream-read-back-gate,
memstream-read-back-plants-2 (plants file handoff/MEMSTREAM-READ-BACK-plants.txt, 8 plants;
dir /mnt/zram/claude/MEMSTREAM-READ-BACK/plants-2).

## Done
- Probe (clean room, black box, glibc 2.39 on mei): section `memstream_read_back` in
  `crates/core/tests/oracle/stdio_diff.c` (sizes 0/1/31/10000 x rewind/fseek SET/CUR/END/fsetpos x
  fread/fgetc/fgets/getline; open_wmemstream x fgetwc/fgetws; mid-buffer seeks; `rb_mixed` for
  past-the-end, write-after-read, flush; `scipy_messagestream`). Expected column: the host
  library (stdio_products.rs diff). Green on mei; the scipy row prints `fread=31`.
- Code (leg 1): `GrowStream` read cursor (`rd`, `rend`), `Backing::ends_input` (a read of nothing on
  a growing buffer leaves feof clear), `grow_tell`, relative seeks made absolute from ftell, flush
  extends the data to a position past its end, `*ptr`/`*size` published only at fflush/fclose.
- Leg 2: named test `scipy_messagestream_reads_back` (s12_stdio_clauses.rs, clause s12_3_c_2);
  `s12_3_c_2` now expects `__freadable` 1 (reference probe: freadable=1 fwritable=1); D-12.14
  amended in records/decisions/D-12/D-12.14.toml (the plan/07-decisions view is train-generated);
  release note docs/release-notes.d/MEMSTREAM-READ-BACK.md; huge_files accept row for
  stdio_compat.rs; long line wrapped.

## Decisions in force
- `*ptr` timing follows the reference (publish at fflush/fclose only); flag #11805 (info).
  scipy works both ways: with `*ptr` NULL it reads back; with `*ptr` set it fflushes first.

## Open
- INFORMATIONAL: `__freading` right after open_memstream: reference 1, libniji 0 (not changed here).
- SUPERSEDED: memstream-read-back-plants (started on 909272425, killed for the line wrap).

## Jobs (final)
- memstream-read-back-gate: rc 0. memstream-read-back-plants-2: 8 CAUGHT, 0 SURVIVED.

## Next step
None for this story: handed back COMPLETE.
