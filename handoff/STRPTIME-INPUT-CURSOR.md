# STRPTIME-INPUT-CURSOR handoff

Branch `task/strptime-input-cursor-3` (STRPTIME-INPUT-CURSOR-3: origin/next d98d234e8 merged in). Role shiki:~/w/sh4.
Head: see handoff/reports/STRPTIME-INPUT-CURSOR-3.json.

## What changed
- `niji::time::parse::strptime(&mut impl Held<Unit = u8>, fmt, loc, env, opts) -> Option<Parsed>`; on a match the
  source has taken the bytes used (the boundary returns `base + taken()`). Every input read goes through
  `parse::input::Input` (`at`, `decode`), which marks the attempt short when it looks past the known bytes before the
  end; a short attempt runs again after `text::more` (linear). Priming: `while known < FIRST_LOOK (32) && !ended`
  (length test first, so a text with a tail pays what one without does: the tail bar). `strptime_known` is `pub(crate)`.
- strptime/strptime_l: `strz::byte_text(s)` + `ZText::first_window()` (new; was `without_head`): the cursor at the
  text's start, no head, first window learnt inline (one scanner call to the end of the aligned 64-byte group;
  `group_rest` is the one helper for that rule, shared with `learn_at`). The format stays `strz` (measure-sites reason rows).
- getdate/getdate_r: each template line parses the input as a `Known` slice.
- `bench/c/cbench_time.c` row `strptime_tail200`; `bench/waste/limits.tsv` strptime tail limit 2.
- strz test `a_first_window_ends_at_its_group_or_the_text_end`; plants file handoff/STRPTIME-INPUT-CURSOR-plants.txt (4).

## Profile (wl_trace on strptime_iso, mei, release; instructions in call 11)
- base 6aa4a10f6: 1250 (walk entered at instr 156). First head 721ba82e8: 1302 (walk at 253): the parse was 46
  cheaper, the set-up 97 dearer (out-of-line learn_at+strnlen 49 vs strlen 19; priming-loop checks; ZText fields
  loaded from the caller's copy).
- ad95660c3 (priming stops once ended): 1288. 0bf7892c6 (cursor rebuilt from constants): 1260.
  831b3a529 (first window inline): 1235.

## Numbers (counts, NIJI_FULL_PROFILE=1, libniji instr/call; glibc 475.5)
- base: strptime_iso 1277.5; tailcost strptime T=0 1263, T=4000 1577.
- counts3 (831b3a529): strptime_iso 1261.4 (-16.1 vs base), strptime_tail200 1261.5; tailcost 1248 -> 1255 (+7: over
  the limit 2, the priming order; fixed on the final head by testing the length first; counts5 verifies).
- counts5 (8c623e139, mei): strptime_iso 1264.0, strptime_tail200 1260.3; tailcost 1251 -> 1254 (+3).
- STRPTIME-INPUT-CURSOR-2 counts (8c623e139, keke): strptime_iso 1265.4 (-12.1 vs base), strptime_tail200 1261.5;
  tailcost 1251 -> 1254 (+3, base +314). The +3 is a constant (no read grows with T): within limit 2 + slack 16.
  The job's rc 1 is waste-counts' run row `strtod_digits` (63.07 per unit vs limit 51.1), red identically on the
  merge base (strptime-input-cursor-base, 63.07): not this change.

## Jobs
- Final head 8c623e139 (STRPTIME-INPUT-CURSOR-2, keke role n2, run one after another): strptime-input-cursor-2-gate2
  (rc 0, the 12 story files, synced with --base origin/next), strptime-input-cursor-2-plants (4 of 4 CAUGHT;
  handoff/STRPTIME-INPUT-CURSOR-2-plants.txt), strptime-input-cursor-2-counts2 (rc 0, the bench rows without
  waste-counts: strptime_iso 1265.2, strptime_tail200 1261.2).
- Superseded there: strptime-input-cursor-2-gate (selected nothing: synced against the stacked branch, 0 changed
  files); strptime-input-cursor-2-counts (rc 1 on strtod_digits only, as above; its tail numbers are quoted above).
- Superseded on mei: strptime-input-cursor-gate3 (red: plants5 and counts5 rebuilt target/niji in the same role
  under it; no code cause), and the earlier runs below.
- Superseded: -counts/-counts2/-counts3 (older heads), -plants/-plants2 (older heads), -plants3 (test did not
  compile: Held not in scope), -gate and -gate2, -plants4, -counts4 (killed: clippy red on that head), -trace-* (profiling only), -base (baseline).

## STRPTIME-INPUT-CURSOR-3: merge with next (shiki sh4; NIJI_FULL_PROFILE=1; instr/call)
- Conflicts: parse.rs keeps next's out-of-line `day_name`/`month_name` and typed locale keys; `%`, `%n`, `%t` keep
  `Input::at`. limits.tsv keeps next's rows (strpbrk 2); strptime tail limit 3 (measured below; next's row was 320).
- Code-health ratchet notes on the merged head, fixed: `Input::short` -> `looked_past` (a tier name); `%Z`'s loop
  moved into `skip_while`, shared with `skip_space` (conversion had grown 120 -> 124 lines). No behaviour change.
- Against current next (baseline job, d98d234e8): strptime_iso 1261.6 -> 1264.2 (+2.6, +0.2%; next got cheaper
  since 6aa4a10f6, so the earlier -12 is gone). Waste tail row: 1251 -> 1254 (slope 3.0; next ~+310).
- Probe (work dir align.c: "2024-01-02" + T bytes, each offset of a 64-byte group, static libc.a):
  branch T=0 1257; T=200 and T=4000 equal at every offset (no growth): +3 at offsets 0-31, +69 at 33-53, about 0
  at 32 and 54-63. next: T=0 1254; T=200 +42..50, T=4000 +308..322. The +69 is the priming: a first window of
  11-31 bytes holds the date but is under FIRST_LOOK (32), so one more group is learnt. cbench `strptime_tail200`
  (a stack array) lands in that range on shiki's static build: 1333.3 there, 1267.2 dynamic.
- Jobs (final head): strptime-input-cursor-3-gate3, -plants3 (5 plants), -counts2; evidence: -waste (rc 1 on
  strtod_digits only), -base (baseline on next). Superseded: -gate, -counts, -plants2 (same code; stale by file
  times after the baseline sync), -plants (%Z msg).
- gate2 rc 1 only on aio_products::aio_equals_the_reference (eperm-off, line 217: aio_suspend gave EAGAIN
  after its 600 ms timeout, SIGUSR1 at 100 ms; the reference EINTR). AIO is untouched; -gate passed it on the same
  code. Coordinator #11620: the known AIO-SUSPEND-SIGNAL race (AIO-SUSPEND-SIGNAL-2); gate rerun once as gate3.
- So at 21 of 64 offsets a short tail (about 500 bytes or less) costs up to ~27 more than next; averaged over
  offsets T=200 is about 19 cheaper than next and long tails far cheaper. RULING NEEDED in the report.

## Open / next
1. Merged with next; gate, plants and counts green on this head (the waste job red only on strtod_digits,
   ruling #11518). Open: the ruling on +2.6 strptime_iso and the +69 priming at offsets 33-53 (section above).
   Next step if asked: make the priming cheaper or skip it when the first window already holds what the format
   needs (profile the extra learn first; the retry costs a whole re-parse, so do not just drop the priming).
- INFORMATIONAL: waste-counts is red on next itself: run row `strtod_digits` 63.07 per unit vs limit 51.1.

## Do not redo
- The restart design over a RefCell or `&mut self` parse: RefCell costs a borrow per byte; the parse holds slices.
- The profile above; the parse itself (toward the 930 bar) is not this story.
