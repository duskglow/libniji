# MEMSTREAM-FREADING: the stdio_ext direction after fflush and repositioning

Branch `task/memstream-freading` (from next d4e13a266). Build role keke `~/w/r4`. Plants file
`handoff/MEMSTREAM-FREADING-plants.txt`.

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
  rewind or fseek 1011 (also after fflush). Before this change libniji gave 0011 after any fflush or seek.
- The reference returns raw nonzero values (2048, 4, ...), not 1. The man page asks only for nonzero; libniji
  keeps 1 and the test compares truth values.

## Change
- `State::last` (crates/core/src/stream.rs): the direction reported while the buffer is idle. `idle()` keeps
  the role it leaves; `State::seek` sets `Reading` after its full path (the in-window path is already reading).
  `State::reports` answers for the queries; `stdio_compat::info` gives `reading = readable && (!writable ||
  reports(Reading))` and the same for writing.
- Test `stdio_ext_direction` in crates/boundary/tests/s12_stdio_symbols.rs: 54 fmemopen rows and 5 tmpfile
  rows, with the reference column as the expected value.

## Jobs (keke)
- `memstream-freading-gate-6` (clippy, static, affected --run --base origin/next) and
  `memstream-freading-plants-4` (3 plants: keep, seek, fresh) on the synced final head (leg 2).
- gate-4 was red on `static: lab-names` (a host name in the test's doc comment); e59dd0eaa names the
  reference system instead. plants-3 was killed so that both jobs run on the same content.
- gate-5 was red on `static: private-paths` (home paths in this note and the report), now `~`.
- Superseded: gate to gate-5, plants to plants-3.

## Next step
Done in leg 2: gate-6 green, plants-4 3 of 3 caught, precheck GREEN on aaf8e43f1. Nothing left but landing; the precheck was
`cargo xtask precheck --jobs memstream-freading-gate-6,memstream-freading-plants-4 --head <synced head>` in
keke `~/w/r4`. The hand-back followed `ops handback-check`.
