# STRPTIME-SETUP-ONCE: strptime derives its locale and environment facts once, and reads its input through the cursor

Id: STRPTIME-SETUP-ONCE
Kind: code
Priority: 58
Size: M
Host: -
Model: opus
Effort: high
BUDGET: 120 tool calls / 200k
Premise: PERF-PATTERN-AUDIT (keke, Zen 1, next 9b818d928, drift 0): strptime("2024-01-02", "%Y-%m-%d") costs glibc 465 instructions per call, libniji 4870 (10.5x), with no tail; a tail of 200 / 4000 bytes adds 42 / 314 more (s23_time.rs:357, 363: `strz` of the input and the format). The fixed part is per-call set-up in `parse::strptime` (crates/core/src/time/parse.rs:193-199: `Time::of(loc)`, the encoding and alt-digit queries, `Process::new()` at timefmt.rs:189, then `finish`); which of them costs the 4400 is not measured yet. Log and date parsers call strptime per line.

Pillars: derive once (pillar 3: locale-derived facts reachable only through a record built once per locale) and the
cursor (pillar 1) for the input; no per-function memo beside the locale record.

## The change

1. Profile first (`perf record` on a counts loop of the call above, libniji only): name the top three costs. Decision
   rule: a cost that depends only on the locale moves into the locale's derived record (pillar 3); one that depends on
   the process environment (time zone) is read only for the conversions that need it (`%Z`, `%z`, `%s`); anything
   else is a separate finding in the hand-back.
2. The input through the cursor; strptime's return value from the cursor's position. getdate/getdate_r likewise.

## Decision rule and bar

- Done when the call above is at most 2x glibc (930) and flat in the tail (T = 4000 minus T = 0 at most 2); if the
  profile shows the remainder is the parse itself, stop at the set-up and report the rest with numbers.
- Behaviour identical in every locale the conformance suite covers (names, eras, alt digits, `%Z`); plants on each
  moved derivation.
- No start-up count and no bench row worse; proof rows `strptime_tail200` (added by PERF-NUM-PARSE-CURSOR) and a new
  `strptime_iso` (the call above).

**JOBS:** gate, plants, counts.
First line of the hand-back: COMPLETE:, INCOMPLETE: or DO NOT LAND:.
