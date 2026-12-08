# STDIO-PERF-FOLLOWUPS (handoff)

State: branch `task/stdio-perf-followups`, head 277233cdf (pushed, synced to mei:~/w/s2), base origin/next 70c0bf170. Role mei:~/w/s2. Decision in
force: D-12.35 (new). Plants: handoff/STDIO-PERF-FOLLOWUPS.plants. Report: handoff/reports/STDIO-PERF-FOLLOWUPS.json.

## What this run did
1. printf `'`/`I` (#7764 (a)): `float_text_general` and the integer `'`/`I` branch built the text in
   `InlineVec<u8, 128>` scratch buffers (and the grouping cut list in `InlineVec<usize, 32>`), which allocate past their
   room. Now `Localized` (crates/core/src/printf.rs) is a `Sink` that rebuilds the formatter's text as it comes: sign
   flags, `0x` prefix, grouping by `top_cut`/`group_size` (cut to cut, per group; repeat tail by division), locale
   digits by `put_local`, straight into the field's units (`ToUnits`). Integer digits are held (320 bytes, every
   `double`) until the first non-digit gives their count; a longer run (`long double`) makes a counting first pass and
   a second pass with the count known (sign skipped). `float_text_general` keeps its signature (printf_registry uses it)
   on the same code.
   Proof of identical output: two core tests compare with the previous implementation kept as a test oracle, in 13 check
   locales (grouping lists `\3\3`, `\3\2`, `\1`, `\3\0\2`, `\2\177`, `\177`, `\0`, empty, `\4\1\2`; empty separator;
   Arabic digits, radix and separator; U+202F separator): every integer run 0..400 digits whole and split, and floats
   (F64 edge values, F80 up to 2^4000) in every style, 4 precisions, 16 flag sets. Allocation: new no_heap rows `%If`
   1e308, `%I'f` -1e308, `%ILf` 2^13000, `%I'.400e`, wide `%If` (failinject: 0 calls, same result when refused).
2. fopen/fclose atomics (F-09): `RawMutex::{try_lock_alone, lock_raw_alone, release_alone, unlock_alone}` (crates/rt),
   `StreamLock::{lock_alone, unlock_alone}` and `Env::alone` (crates/legacy stdio_compat; `with_list` uses them),
   Glue/fclose pass `thread::lock_alone()` (MUTEX-2's sticky flag, cleared before any thread is cloned). The flag is
   asked again at release (a cookie function may create a thread inside); either form of take/release leaves the same
   word, so a lock taken alone and released after a thread exists is correct.
3. Counts (mei ~/work/stdio-perf-followups: probe.c, lib.sh, measure.sh -> measure.tsv, text-*.txt; perf
   instructions:u and mem_inst_retired.lock_loads:u, 20000 calls minus 0, per call). Base = origin/next 70c0bf170
   built in /mnt/zram/claude/stdio-perf-followups/base. On cda4eb (before the last fix, job counts-4):
   fopen+fclose base 785.1 instr / 6.001 lock loads -> head 834.1 / 0.001 (glibc 889.1 / 0);
   %'f 1e300 en_US 41794.6 -> 35209.8 (glibc 117913); %'.2f small 2691.0 -> 2754.0 (glibc 2959.9);
   %If 1e300 C 65028.9 -> 65997.0 (glibc 123272). Text: base == head byte-identical (105 rows, C/en_US/fa_IR/ar_SA/
   hi_IN incl. swprintf); head == glibc except 3 C-locale `I` rows (below).
   277233cdf (last commit) targets the three slower rows: no held buffer (320-byte clear) without grouping, ASCII-
   identity digits kept in runs, `#[inline]` dropped from StreamLock::lock_alone/unlock_alone (the fopen profile
   showed `close` no longer inlined into fclose: +49 instr). NOT YET MEASURED.

## Jobs started on 277233cdf (mei) - wait for them: ~/bin/jobwait --max 560 <labels>
stdio-perf-followups-t5 (unit + no_heap), -counts-5 (measure.sh; then cat measure.tsv), -plants-3, -gate-3.
SUPERSEDED: t1..t4, counts, counts-4 (older heads), plants (old head, killed), plants-2/gate/gate-2 (killed for resync),
lint (rc 0 on 1st WIP head: rerun `cargo xtask clippy && cargo xtask static` on the final head).
CAUTION: sync_role keeps mtimes; after a sync, touch the changed files on the role or cargo may reuse stale builds.

## Exact next step
1. jobwait the four jobs. If counts-5 shows any head row above base (instr/call), fix or revert that part
   (fopen: try leaving fclose's stream lock as before and keep only the list-lock change; printf small: the 320-byte
   held clear is the suspect) and re-measure. Keep only changes no row is slower for, or report the cost.
2. Lint job on the final head; then squash nothing, write a final commit message (why-body, Co-Authored-By), push.
3. handoff/reports/STDIO-PERF-FOLLOWUPS.json; ops handback-check STDIO-PERF-FOLLOWUPS --head <sha> --jobs <labels>.
4. RULING NEEDED for the hand-back: the reference prints only the radix for %If / %I'f of 1e300 and %I'Lf of
   -1e400L in the C locale (rc 1, "."; "-." rc 2); libniji prints every digit (unchanged by this story, base the same).
   Recommend: keep libniji's text, record a differences row (docs/differences.d) - needs the maintainer.

## Not done (next)
- #7764 (b) registered conversions still allocate (handler output via open_memstream, `TryVec` slots/ptrs/classes,
  unbounded Hooks parse, vfwprintf `CollectWide`). Needs a stack `FILE` whose writes go to the destination `Out`, a
  stdio design change: its own story.
- The alone path of the locks is reachable only in programs the runtime started (not under `cargo test`), so its
  plants would need a product-linked program; its proof here is the LOCK-load count.

## Not to redo
The design above; the oracle tests.
