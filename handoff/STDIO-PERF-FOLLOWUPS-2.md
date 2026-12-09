# STDIO-PERF-FOLLOWUPS-2 (handoff)

State: branch `task/stdio-perf-followups-2`, code head af63c935c (handoff commit on top), merge base with origin/next
70c0bf170. Role keke:~/w/n1. Decision in force: D-12.35 (records/decisions/D-12/D-12.35.toml, lock item only).
Plants: handoff/STDIO-PERF-FOLLOWUPS-2.plants. Report: handoff/reports/STDIO-PERF-FOLLOWUPS-2.json.

## Scope (coordinator note 12-09 02:34Z, owner: STDIO-ENGINE-DESIGN-ANALYSIS #9503 adopted)
Only the fopen/fclose atomics item lands. The printf allocation items (grouped/%I floats, registered conversions,
asprintf) move to PRINTF-ONE-ENGINE. Commit af63c935c puts crates/core/src/printf.rs and the matching no_heap rows of
crates/boundary/tests/s12_stdio_symbols.rs back to the merge base. The streamed-grouping work, with its oracle tests
and plants, stays in this branch's history at 0e322dd5c (see handoff/STDIO-PERF-FOLLOWUPS.md) for that story to
consult. The open ruling #9508 (%If 1e300 in the C locale: the reference prints only the radix) moves with printf.

## Net change vs next (merge base)
crates/rt/src/sync.rs (RawMutex::{try_lock_alone, lock_raw_alone, release_alone, unlock_alone}),
crates/legacy/src/stdio_compat.rs (StreamLock::{lock_alone, unlock_alone}, Env::alone, with_list, and new
with_list_inner), crates/boundary/src/stdio.rs (Glue::alone, fclose stream lock), D-12.35, release note.
This run: link and unlink (no user code runs under the list lock there) read MUTEX-2's flag once (with_list_inner);
with_list (flush paths, which may run cookie functions) still reads it again before the release.

## Counts (keke, Zen 1; job stdio-perf-followups-2-counts-1; probe = fopen("/dev/null","w")+fclose, 20000 pairs
minus 0, instructions:u / cycles:u per pair, 3 reps, instructions identical in every rep)
glibc 892.1 / next 785.1 / inherited head 803.1 / this head 800.1 instr. Cycles: next 640-676, this head 623-625.
LOCK-load counts (Skylake only) were measured by the previous leg on mei: 6.001 -> 0.001 per pair.
ACCEPTED COST: +15 instructions per pair vs next (the flag checks replacing 6 LOCK instructions); cycles lower.
Further fix-forward if wanted: in fclose, read the flag once for unlink and the stream-lock take (needs an
`unlink` that takes `alone`), about 3 more instructions.

## Not to redo
Lone-thread lock proof is the counts job (the paths run only in runtime-started programs, not under cargo test).

## Next step
If the gate or plants on the final head is red: fix on top, resync, rerun. Otherwise nothing remains; land.
