# PERF-NUM-PARSE-CURSOR: the number and address parsers read their input through the NUL-bounded cursor, and the bench gets long-tail rows

Id: PERF-NUM-PARSE-CURSOR
Kind: code
Priority: 66
Size: M
Host: -
Model: opus
Effort: high
BUDGET: 130 tool calls / 200k
Premise: PERF-PATTERN-AUDIT measured (keke, Zen 1, next 9b818d928, jobs perf-pattern-audit-counts and -counts-2, drift 0) instructions per call with a fixed head and a tail of 0 / 200 / 4000 bytes the result does not need. glibc -> libniji: strtoul "12345" 199/206/206 -> 225/273/545 (`strz` at s08_numeric.rs:401-452: the whole string is measured, 80 per 1000 bytes); a64l "abc" 43/43/43 -> 93/137/409 (s08_numeric.rs:1146, reads at most 6 characters); inet_aton "10.1.2.3 " 650 -> 431/471/743 and ether_aton 247 -> 246/286/558 (s15_sockets.rs:212-481); strtod "1.5" 684 -> 238/368/368 (a fixed window, a local shortcut). Signed strtol is flat through another local shortcut (`STRTOL_HEAD = 20`). No bench row has a tail, so none of this shows.

Blocked on: the NUL-bounded cursor (EFFICIENT-BY-CONSTRUCTION pillar 1; STRTOL-HEAD-PARSE is its first adopter). The
coordinator sets `Stacks-on:` to the story that lands the cursor. Fix through the cursor only: no new `strz_n` head,
no new fixed window (owner 12-10, systemic first).

## The change

1. strtoul, strtoull, strtoumax, strtoul_l, strtoull_l, `__strtoul_internal`, `__strtoull_internal`, the
   `__isoc23_` forms: the parser reads through the cursor; the end pointer comes from the cursor's position.
2. strtod, strtof, strtold, atof and their `_l`/`_internal`/f128 forms: the same; the fixed window and its fallback
   go (name the retired shortcut in the commit).
3. a64l, inet_aton, inet_addr, ether_aton, ether_aton_r: the same.
4. If STRTOL-HEAD-PARSE has not retired `STRTOL_HEAD`, retire it here: one engine, one input path.
5. Bench rows (new, in the C bench that holds the strto* rows; limits in bench/budgets.tsv). Each row has the same
   head as an existing short row and a tail, so a length-dependent cost is visible from now on:
   `strtoul_tail200`, `strtoul_tail4000`, `strtod_tail200`, `strtod_tail4000`, `a64l_tail200`,
   `inet_aton_tail200`, plus `wcstol_tail200`, `wcscmp_diff0_4000`, `strspn_tail4000`, `strtok_r_line200`,
   `snprintf_lit200`, `strptime_tail200` (rows for the other briefs of this audit; each is a recorded gap until its
   brief lands). Tail text: `,lorem ipsum ...` repeated (the audit kit's `fill`).
   Use handoff/perf-pattern-audit/kit/tailcost.c as the reference for the inputs.

## Decision rule and bar

- Done when every row in 1-3 is flat in the tail: T = 4000 minus T = 0 at most 2 instructions per call (glibc's own
  slope is 0-2 here), and each T = 0 row is no worse than today.
- Behaviour identical: errno, end pointer, base 0/16 prefixes, overflow saturation, locale decimal point, and reading
  no byte past what the grammar needs (a string that ends at a page end), proved by the existing conformance tests
  plus plants on the cursor use.
- No start-up count and no bench row worse (`cargo xtask bench --compare --counters` on the strto* bench, before and
  after, both libraries).

**JOBS:** gate, plants, counts.
First line of the hand-back: COMPLETE:, INCOMPLETE: or DO NOT LAND:.
