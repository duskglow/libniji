# STDIO-PERF-FOLLOWUPS (handoff)

State: branch `task/stdio-perf-followups`, code head 0e322dd5c (pushed; handoff commit on top), base origin/next
70c0bf170 (merge base). Role mei:~/w/s2. Decision in force: D-12.35 (new). Plants: handoff/STDIO-PERF-FOLLOWUPS.plants.
Report: handoff/reports/STDIO-PERF-FOLLOWUPS.json.

## What this story did
1. printf `'`/`I` (#7764 (a)): no allocation for any length. `Localized` (crates/core/src/printf.rs) is a `Sink` that
   rebuilds the formatter's text as it comes (sign flags, `0x`, grouping cut to cut, locale digits by `put_local`) into
   the field's units. Integer digits: a run that arrives whole in one put is streamed; otherwise held in a room sized
   from `int_digits_bound` (64 bytes below about 2^186, else 320); a longer run is counted and formatted again (a low
   bound costs a pass, never output). ASCII groups go out through a 64-byte `Chunk` (a multibyte separator is never
   split). Proof: oracle tests (previous implementation kept as test oracle, 13 check locales), the bound test
   (every double exponent), no_heap rows (%If 1e308, %I'f, %ILf 2^13000, %I'.400e, wide %If: 0 allocations).
2. fopen/fclose atomics (F-09): `RawMutex::{try_lock_alone, lock_raw_alone, release_alone, unlock_alone}`,
   `StreamLock::{lock_alone, unlock_alone}`, `Env::alone`; flag = MUTEX-2's `lock_alone()` (cleared before a thread is
   cloned), asked again at release (a cookie function may create a thread). Alone, the release is a plain store
   (no sleeper can exist while no other thread has).
3. Counts (mei ~/work/stdio-perf-followups/measure.sh; perf instructions:u, mem_inst_retired.lock_loads:u, cycles:u;
   20000 calls minus 0, per call), job counts-9 on 0e322dd5c, base / head / glibc instr:
   fopen+fclose 785.1 / 803.1 / 889.1 (LOCK loads 6.001 -> 0.001; cycles 670 -> 581 same run, 819 -> 745 in counts-8);
   %'f 1e300 en_US 41800.6 / 33098.5 / 117913.1; %'.2f small 2684.0 / 2670.0 / 2959.9; %If 1e300 C 65028.9 / 50518.8 /
   123272.2. Text base == head byte-identical (105 rows incl. swprintf, 5 locales).
   ACCEPTED COST: fopen+fclose +18 instructions per pair (6 flag checks replace 6 LOCK instructions); cycles lower.
   Fix-forward if wanted: one flag read for link/unlink (their closures run no user code).

## Jobs (mei)
Final head: counts-9 (rc 0), t6 (rc 0: niji lib printf tests incl. bound test, niji-legacy, niji-rt), plants-4 (8/8 CAUGHT),
gate-4 (`~/bin/jobwait --max 560 stdio-perf-followups-plants-4 stdio-perf-followups-gate-4`). Older: gate-3/plants-3
green on 277233cdf; counts-5 invalid (gate rebuilt target/niji during it).

## Open
- RULING NEEDED: the reference prints only the radix for %If / %I'f of 1e300 and %I'Lf of -1e400L in the C locale
  (rc 1, "."; "-." rc 2); libniji prints every digit (unchanged by this story). Recommend: keep libniji's text and
  record a differences row (docs/differences.d).
- #7764 (b) registered conversions still allocate (handler output via open_memstream, TryVec slots, vfwprintf
  CollectWide): needs a stack FILE writing to the destination; a stdio design change, its own story.
- The alone lock paths run only in runtime-started programs (not under cargo test): proof is the LOCK-load count.

## Next step
If gate-4 or plants-4 is red: fix on top, resync (touch changed files on the role), rerun. Else nothing; hand back.
