# PERF-WIDE-CURSOR: wide-string functions read through the cursor, with a vector wide scanner under it

Id: PERF-WIDE-CURSOR
Kind: code
Priority: 64
Size: L
Host: -
Model: opus
Effort: high
BUDGET: 150 tool calls / 220k
Premise: PERF-PATTERN-AUDIT (keke, Zen 1, next 9b818d928, drift 0), instructions per call with a fixed head and a tail of 0 / 200 / 4000 wide characters, glibc -> libniji: wcstol 214/235/235 -> 268/1278/20278; wcstod 721 -> 268/1287/20287; wcscmp with strings that differ at the first character 32 -> 59/2059/40059; wcscoll (C locale) 60 -> 93/2093/40093; wcschr with the match at index 2 28 -> 68/1268/24068; wcsspn 57 -> 126/1126/20126. Cause: `strz::wcsz` (109 sites) measures every wide argument whole before work, with a Rust loop of 5 instructions per unit (strz.rs header: "Wide text is still scanned unit by unit"); comparisons measure both strings. The C layer has vector scanners for bytes only.

Blocked on: the NUL-bounded cursor (EFFICIENT-BY-CONSTRUCTION pillar 1). The coordinator sets `Stacks-on:` to the
story that lands it. Fix through the cursor (its wide form), never with per-function `wcsz_n` heads.

## The change

1. The missing primitive: a wide (4-byte unit) zero-unit scanner in the C layer, the same contract as the byte
   scanners (aligned vector reads that never cross a page, D-4.14; the D-4.21 rescan rule), so `wcsz`, `wcslen` and
   the cursor's wide form all use it.
2. The wide cursor over it; then the entry points: every `wcsto*` (with `_l`, `_internal`, `__isoc23_`), wcscmp,
   wcscoll and wcscoll_l (stop at the first difference that decides the order), wcschr, wcschrnul, wcsspn, wcscspn,
   wcspbrk, wcscasecmp(_l), wcstok. Functions that need the whole string (wcslen, wcsdup, wcscpy, wcscat) keep a
   whole measure, now vectorised; each such site gets its written reason in the pillar's allow-list.

## Decision rule and bar

- Done when the rows above are flat in the tail (T = 4000 minus T = 0 at most 5 instructions per call), the T = 0
  rows are no worse, and wcslen of 4000 units falls below 1 instruction per unit.
- Behaviour identical (results, end pointers, errno; no read past the terminator's page, proved by the scanner's
  page-end tests); plants on the scanner and on two adopters.
- No start-up count and no bench row worse; the bench rows `wcstol_tail200` and `wcscmp_diff0_4000` (added by
  PERF-NUM-PARSE-CURSOR) are the proof rows; add `wcschr_tail4000` and `wcslen_4000`.

**JOBS:** gate, plants, counts.
First line of the hand-back: COMPLETE:, INCOMPLETE: or DO NOT LAND:.
