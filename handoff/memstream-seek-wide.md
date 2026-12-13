# MEMSTREAM-SEEK-WIDE: handoff

Branch task/memstream-seek-wide, stacked on task/memstream-read-back-2 (not landed; synced with
`--base origin/task/memstream-read-back-2`). Code head 18fcbc84f; role keke:~/w/n2.
Plants file handoff/MEMSTREAM-SEEK-WIDE-plants.txt.

## Premise check
- Two of the three differences in the brief were already gone on the stacked base (READ-BACK-2):
  fgetc after rewind reads 'a' (no EBADF), and the open_wmemstream ftell counts wchar_t units (4,
  not 16). They were measured against next, which lacks the read-back. The remaining differences
  were SEEK_END after a seek from position 0 (0, data lost) and the 18 memory-stream flag rows.
- MEMSTREAM-FREADING has not landed (work in progress, not pushed), so it is not merged. Its
  fmemopen and file r+ rows are its own test. This branch covers the 18 memory-stream rows of the
  72-row flag table.

## Done
- One end of the data (`GrowStream::len`; `rend` removed). A seek or a nonzero ftell from a
  nonzero write position ends the data at that position; one from position 0 keeps the end.
  Reads stop there; SEEK_END counts from there. Black-box probes: 74 operation sequences, byte
  and wide, all match.
- A seek past the data extends it with zeros at once (`grow_fill`), or fails with ENOMEM and
  moves nothing, as the reference does (probe: fseek to 2^40 gives -1/ENOMEM there). Invariant:
  pos <= filled and len <= filled.
- `info()`: Kind::Grow answers __freading = !wide and __fwriting = 0 in every state, as the
  reference does. A separate match after the generic Info, so it merges beside FREADING's change
  to the generic lines.
- Oracle section `memstream_positions` in stdio_diff.c (192 rows: flags, the 30 seek rows plus
  the 'Z' write after each, and op sequences, byte and wide). D-12.14 amended; release note.

## Open / informational
- libniji's malloc(2^40) and realloc to 2^40 succeed on keke (overcommit heuristic), where the
  reference returns ENOMEM. A memstream fseek to 2^40 then zero-fills and is SIGKILLed. Before
  this change the kill came at fflush/fclose, unless a rewind came first. Root cause in the heap.
  This is not a memstream fix.
- After FREADING lands: merge next, and check that its generic `reading`/`writing` lines and the
  Grow match sit together (no conflict expected).

## Next step
None once memstream-seek-wide-gate and memstream-seek-wide-plants are green.
