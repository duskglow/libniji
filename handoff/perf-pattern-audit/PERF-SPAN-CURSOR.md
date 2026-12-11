# PERF-SPAN-CURSOR: span, token and version-compare functions stop where their answer is decided

Id: PERF-SPAN-CURSOR
Kind: code
Priority: 62
Size: M
Host: -
Model: opus
Effort: high
BUDGET: 120 tool calls / 200k
Premise: PERF-PATTERN-AUDIT (keke, Zen 1, next 9b818d928, drift 0), instructions per call with the answer decided in the first 5 bytes and a tail of 0 / 200 / 4000 bytes, glibc -> libniji: strspn 36 -> 127/167/439; strcspn 43 -> 116/156/428; strpbrk 41 -> 119/159/431; strtok_r (first token of "ab cd...") 124 -> 163/203/475, per token, so a line of n bytes with k tokens costs O(n x k); strsep 70 -> 132/172/444; strverscmp (differ at byte 0) 44 -> 107/187/731 (both strings measured); strcasestr 247/284/293 -> 306/379/651. Sites: s04_strings.rs:431, 527, 539-551 (`strz` of the subject), 866-902 -> string_compat -> conv.rs:1027 `CText::text_at` (measures the remaining string every call).

Blocked on: the NUL-bounded cursor (EFFICIENT-BY-CONSTRUCTION pillar 1). The coordinator sets `Stacks-on:` to the
story that lands it. Through the cursor only; the set argument (`accept`, `reject`, `delim`) may stay measured (it
is the table being built; name that reason in the pillar's allow-list).

## The change

1. strspn, strcspn, strpbrk (and the `__strspn_c*`, `__strcspn_c*`, `__strpbrk_c*` forms): the subject through the
   cursor's span/find-any operation.
2. strtok, strtok_r, `__strtok_r`, strsep, `__strsep_*`: the legacy `CText::text_at` path reads through the cursor;
   one pass finds the token end and the next start.
3. strverscmp (and versionsort, which calls it): both strings through two cursors, stopping at the deciding byte.
4. strcasestr: the haystack through the cursor (the needle stays measured: its length drives the search).

## Decision rule and bar

- Done when each row above is flat in the tail (T = 4000 minus T = 0 at most 2 instructions per call) and no T = 0
  row is worse. Then, separately, record the remaining T = 0 gap (strspn 127 vs 36) in the saturation register: a
  fixed-cost gap is the next story's, not this one's.
- Behaviour identical (results, the strtok save pointer, strsep's NUL write), proved by the existing tests; plants on
  each changed path (one per function group).
- No start-up count and no bench row worse; proof rows `strspn_tail4000` and `strtok_r_line200` (added by
  PERF-NUM-PARSE-CURSOR) plus the existing strspn/strtok rows.

**JOBS:** gate, plants, counts.
First line of the hand-back: COMPLETE:, INCOMPLETE: or DO NOT LAND:.
