# PRINTF-LITERAL-SPAN: the printf engine skips literal text with a span search, and any format's plan is derived once

Id: PRINTF-LITERAL-SPAN
Kind: code
Priority: 70
Size: M
Host: -
Model: opus
Effort: high
BUDGET: 130 tool calls / 200k
Premise: PERF-PATTERN-AUDIT (keke, Zen 1, next 9b818d928, drift 0): snprintf with format "%d" followed by 0 / 200 / 4000 bytes of literal text costs glibc 497/784/3883 (8-byte buffer) or 497/623/1594 (8 KiB buffer), libniji 385/1684/24756 and 385/1692/25130: 6.1 instructions per literal byte against glibc's 0.27-0.85. Cause: `printf::parse_from` (crates/core/src/printf.rs:514-540) walks literal text one unit at a time through an indexed closure, generic over the unit, with no span search in its input abstraction; the boundary measures the format first as well (conv.rs:2679, `printf_text`). The plan cache keeps only formats of at most 40 bytes (`PLAN_CACHE_FMT`, printf.rs:1972), so a longer format is parsed again on every call. Every printf with literal text pays this; log lines are mostly literal text.

Pillars: one engine (pillar 2, PRINTF-ONE-ENGINE's engine stays the only one) reading its format through the cursor
(pillar 1), whose find(byte) operation is the span search; derive once (pillar 3) for the plan. If the cursor has not
landed, ask the coordinator for `Stacks-on:`; do not add a local `memchr` beside the engine's input type.

## The change

1. The engine's format input offers "the next `%` from here" as one operation (the cursor's find; vector for bytes,
   the wide scanner for wide formats); `parse_from` skips literal runs with it, and render copies each run in one
   call. The separate format measure at conv.rs:2679 goes (the cursor gives the end).
2. Measure first whether the 40-byte plan cache limit matters once 1 is in: count `snprintf_lit200` with 1 alone. If
   the re-parse of a cached-size-exceeding format still costs more than 1 instruction per format byte, key the cache
   by address and length instead of copying the text (record the decision as a D-12 row).

## Decision rule and bar

- Done when literal text costs at most 1 instruction per byte (T = 4000 minus T = 0, divided by 4000) on both buffer
  sizes, and no existing printf row is worse.
- Behaviour identical, including `%n` positions, truncation return values, positional arguments and registered
  specifiers; the printf oracle tests and plants on the span step.
- No start-up count and no bench row worse; proof row `snprintf_lit200` (added by PERF-NUM-PARSE-CURSOR) plus
  `snprintf_lit4000`.

**JOBS:** gate, plants, counts.
First line of the hand-back: COMPLETE:, INCOMPLETE: or DO NOT LAND:.
