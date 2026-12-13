# MEMSTREAM-FREADING: the stdio_ext direction after fflush, repositioning and a failed write

Branch `task/memstream-freading-2` (leg 3; legs 1-2 on `task/memstream-freading`, from next d4e13a266).
Build role keke `~/w/n1`. Plants files: `handoff/MEMSTREAM-FREADING-plants.txt` (legs 1-2),
`handoff/MEMSTREAM-FREADING-2-plants.txt` (leg 3).

## Scope (challenge #11979, accepted by the coordinator)
- Here: the generic `__freading`/`__fwriting` fix for every read/write stream, with its probe rows as a test.
- Not here: the memstream read/write rows, the seek rows (SEEK_END after rewind loses the data; wide ftell in
  bytes) and the wide rows. They are MEMSTREAM-SEEK-WIDE, stacked on MEMSTREAM-READ-BACK-2. Probe table to hand
  over: chisato `~/w/.scratch/MEMSTREAM-FREADING/work/` (`flags2.c` + `glibc.out`/`niji.out`: 72 flag
  rows; `seek.c` + `glibc3.out`/`niji3.out`: seek, read-back, file rows; keke probe hash 5d85b60ab7a7 for `flags.c`).
  The reference's open_memstream reports 1011 (byte) and 0011 (wide) in every state; reading works there.

## Probe findings (truth values: freading fwriting freadable fwritable)
- fmemopen r: 1010; w, a: 0101 in every state (libniji already matched).
- fmemopen r+/w+/a+ and tmpfile: fresh 0011, after a write 0111, still 0111 after fflush; after a read,
  rewind or fseek 1011 (also after fflush). Before legs 1-2 libniji gave 0011 after any fflush or seek.
- After a failed write (leg 3; keke `~/work/MEMSTREAM-FREADING-2/probe/failw.c`, hash 709d533e2736): an r+ file
  stream whose descriptor is swapped (dup2) for a read-only one reports 0111 after a failed fflush, buffer-full
  drain, straddling fwrite (64-byte buffer, 40 then 30 bytes), unbuffered and line-buffered write, both fresh and
  after read+fseek. In the straddle row the reference's ferror is still 0 (its fwrite kept the bytes buffered);
  libniji's write fails there at once. The test compares only the direction (see INFORMATIONAL in the report).
- The reference returns raw nonzero values (2048, 4, ...), not 1. The man page asks only for nonzero; libniji
  keeps 1 and the test compares truth values (no D-row yet; review note, not blocking).

## Change
- Legs 1-2: `State::last` (crates/core/src/stream.rs), the direction reported while idle: `idle()` keeps the role
  it leaves; `State::seek` sets `Reading` after its full path. `State::reports` answers for the queries.
- Leg 3 (review CR-MEMSTREAM-FREADING-R1 blocker, D-12.39): `State::role` and `State::last` are private to
  `niji::stream`. Outside code reads `State::role()` and changes the role only with `State::begin_reading`
  (read fast paths, `enter_reading`) or `State::write_failed` (the one reset after a failed write: `drain_to`,
  `write_straddle`, `write_direct`). A hand-written reset no longer compiles (plant `hand-reset`).
- Test `stdio_ext_direction` (crates/boundary/tests/s12_stdio_symbols.rs): 54 fmemopen, 5 tmpfile and 10
  failed-write rows; `step()` now rejects unknown step names.

## Not done (review notes, not blocking; for the coordinator)
- `__fpurge`, `setvbuf`'s flush and `release_buffer` go through `idle()`, so they keep the last direction too
  (r+: write then `__fpurge` -> `__fwriting` 1). No probe row covers `__fpurge` yet.
- No D-row for "1, not the raw flag value".

## Jobs (keke)
- Leg 3: `memstream-freading-2-gate` (affected --run) and `memstream-freading-2-plants` (4 plants) on the
  final head; precheck before them was red only on `clippy::panic` in the test (fixed in 76066afe2).
- Legs 1-2 (superseded by leg 3's head): gate-6, plants-4.

## Next step
Landing, once gate and plants are green: `cargo xtask precheck --jobs memstream-freading-2-gate,memstream-freading-2-plants
--head <synced head>` in keke `~/w/n1`.
