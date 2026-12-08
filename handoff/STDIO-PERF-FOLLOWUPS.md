# STDIO-PERF-FOLLOWUPS (handoff)

State: branch `task/stdio-perf-followups`, head HEAD_SHA, base origin/next 70c0bf170. Role mei:~/w/s2. Decision in
force: D-12.35 (new). Plants: handoff/STDIO-PERF-FOLLOWUPS.plants. Report: handoff/reports/STDIO-PERF-FOLLOWUPS.json.

## What this run did
1. printf `'`/`I` (#7764 (a)): `float_text_general` and the integer `'`/`I` branch built the text in
   `InlineVec<u8, 128>` scratch buffers (and the grouping cut list in `InlineVec<usize, 32>`), which allocate past their
   room. Now `Localized` (crates/core/src/printf.rs) is a `Sink` that rebuilds the formatter's text as it comes: sign
   flags, `0x` prefix, grouping by `cut_before` (the grouping list walked per digit, repeat tail by division), locale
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
3. Counts: see the report json (probe ~/work/stdio-perf-followups on mei: probe.c, measure.sh, measure.tsv).

## Not done (next)
- #7764 (b) registered conversions still allocate (handler output via open_memstream, `TryVec` slots/ptrs/classes,
  unbounded Hooks parse, vfwprintf `CollectWide`). Needs a stack `FILE` whose writes go to the destination `Out`, a
  stdio design change: its own story.
- The alone path of the locks is reachable only in programs the runtime started (not under `cargo test`), so its
  plants would need a product-linked program; its proof here is the LOCK-load count.

## Not to redo
The design above; the oracle tests.
