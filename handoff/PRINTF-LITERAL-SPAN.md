# PRINTF-LITERAL-SPAN handoff

Branch: task/printf-literal-span (base: next 7a52806b3). Status: blocked before any code; this branch holds
only this note and the report.

## Why nothing was built

The brief needs pillar 1's format cursor first: the engine reads its format through it, and its
`find(byte)` does the span search. The brief says: "If the cursor has not landed, ask the coordinator for
`Stacks-on:`; do not add a local `memchr` beside the engine's input type." On next 7a52806b3:

- No printf or format cursor exists. The only `Cursor` traits are `num::parse::Cursor` (peek/bump, no
  find; used by scanf's `Reader`) and some unrelated legacy and boundary ones.
- `snprintf_lit200` (from PERF-NUM-PARSE-CURSOR) is not in the bench rows.
- EFFICIENT-BY-CONSTRUCTION, the story that defines the cursor, is still running as a design pass. Its
  implementation briefs wait on the owner's review (coordinator items #429 and #434).

Asked for `Stacks-on:` in flag #10435. No answer had come when this run handed back.

## Corrections to the premise (for the next leg)

- conv.rs:2679 `printf_text` measures a `%s` argument (strz/strz_n), not the format. The format is
  measured by `strz::strz(fmt)` in each printf entry in crates/boundary/src/posix/s12_stdio.rs (e.g.
  :1095 vsnprintf, :1083 vfprintf, :1101 vasprintf). Removing that measure means the core entry points
  (crates/boundary/src/printf.rs, e.g. `vsnprintf` :1242, which takes `KResult<&[u8]>`) take the
  NUL-bounded cursor instead of a slice.
- The literal walk is `parse_from` (crates/core/src/printf.rs:514; loop at about :538): it goes one unit
  at a time through the `at(i)` closure and only stops at `%`.
- The plan cache limit is `PLAN_CACHE_FMT = 40` (printf.rs:1972); `lookup` skips longer formats (:2019).

## Exact next step

Once the pillar-1 cursor brief and PERF-NUM-PARSE-CURSOR have landed, re-admit this story with
`Stacks-on:` set to them. Then do the brief's steps 1 and 2 as written: get a baseline count of
snprintf_lit200 and snprintf_lit4000 on keke first.

## What not to redo

The premise check above (where the format is measured, which cursor types exist).
