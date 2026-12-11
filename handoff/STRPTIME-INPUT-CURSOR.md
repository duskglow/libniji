# STRPTIME-INPUT-CURSOR handoff

Branch `task/strptime-input-cursor` (from next 6aa4a10f6). Role mei:~/w/s2.

## What changed
- `niji::time::parse::strptime(&mut impl Held<Unit = u8>, fmt, loc, env, opts) -> Option<Parsed>`; on a match the
  source has taken the bytes used (the boundary returns `base + taken()`). It parses the known bytes; every input
  read goes through `parse::input::Input` (`at`, `decode`), which marks the attempt short when it looks past the
  known bytes before the end; a short attempt runs again after `text::more` (at least doubles: linear).
  `FIRST_LOOK = 32` bytes are learnt before the first attempt, so a date rarely needs a second one.
  `strptime_known` (the slice form) is `pub(crate)`.
- Held, not bare Source: the parse backtracks inside the known bytes (name candidates, era formats).
- strptime/strptime_l: input through `strz::byte_text(s)` + `ZText::without_head()` (new: windows from the start;
  a date is longer than the 8-unit head, which only added reads). The format stays `strz` (measure-sites reason rows).
- getdate/getdate_r: each template line parses the input as a `Known` slice.
- `bench/c/cbench_time.c`: row `strptime_tail200`. `bench/waste/limits.tsv` strptime tail limit: see Numbers.

## Numbers (mei, release, NIJI_FULL_PROFILE=1, libniji instr per call)
- base (strptime-input-cursor-base): strptime_iso 1277.5 (glibc 475.9); tailcost strptime T=0 1263, T=4000 1577 (+314).
- first head 5edef7a8a+fix (counts): strptime_iso 1432.3, strptime_tail200 1419.2; tail 1419 -> 1413 (-6). Flat,
  but strptime_iso +155: missed the "no worse" bar. Other cbench_time rows within 1.2 instr of base.
- 7baa5ae69 (without_head + inlined attempt, counts2): strptime_iso 1328.1, strptime_tail200 1323.1; tailcost
  strptime T=0 1315, T=4000 1317 (+2: the tail bar met; limits.tsv strptime 320 -> 2). strptime_iso is still +50.6
  over base 1277.5: the "no worse" bar is NOT met. plants2: 3 of 3 CAUGHT.
- Jobs: strptime-input-cursor-base (baseline), -check2 (parse/engine/legacy tests + clippy rc 0), -counts (5edef7a8a,
  superseded), -counts2, -plants (superseded: WARN-NO-MSG regex), -plants2. counts rc 1 = strtod_digits only (below).
  No gate yet.

## Open / next
1. strptime_iso +50.6 over base. Profile it first (counts by symbol on the cbench_time row, NIJI_FULL_PROFILE=1),
   comparing base and head. Suspects: the ZText window path (`learn_at`'s first window to the end of the 64-byte
   group, versus the old single `byte_len`); the priming loop plus `more`'s reveal loop; `Input::at`'s short check
   inside the digit loops. Cheap things to try: prime with one `more` (no FIRST_LOOK loop) when the source has
   ended; or ask ZText for one window of at least FIRST_LOOK bytes. Keep the tail flat (tailcost limit 2).
2. Then the gate (`cargo xtask affected --run`, label strptime-input-cursor-gate), counts again, and the hand-back.
- INFORMATIONAL: waste-counts is red on next itself: run row `strtod_digits` 63.07 per unit vs limit 51.1 (in the
  base job too; not this change).
- Plants (handoff/STRPTIME-INPUT-CURSOR-plants.txt): plants-1 2 CAUGHT + cursor-reads-past-match WARN-NO-MSG (the
  assert's own message, regex fixed to `learnt [0-9]+ bytes`); plants2 reruns all three on 7baa5ae69.

## Do not redo
- The restart design over a RefCell or `&mut self` parse: RefCell costs a borrow per byte; the parse holds slices.
