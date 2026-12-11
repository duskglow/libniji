# H2PH-SIZEOF-LIMIT: sizeof in a constant's expansion is an h2ph limit, not a FAIL

Branch `task/h2ph-sizeof-limit`, code head 110cdd8f3 (the handoff commit follows it), role keke:~/w/n2.

## Decisions in force
- `spec/tools/header_checks/h2ph.py`: one predicate `h2ph_limit(expansion)` (an escaped character constant, or
  `\bsizeof\b`) and one function `verdicts(h, c, got)` that splits differing constants into limit and FAIL.
  `values()` uses both. The NOTE line now reads "constants h2ph cannot translate (escaped character constants, sizeof)".
  Everything else stays strict: a plain constant with another value or no value is still a FAIL.
- Test: `h2ph.py --self-test` (gcc only, no perl or h2ph): a fixture header with an `_IOR`-like sizeof macro, a plain
  sum, `'\0'` and a name that contains `sizeof` (FIX_sizeof_N, which must stay strict) goes through `c_constants` and
  `verdicts`. The s12 header test (`network_headers_pass_header_check`) runs it, so a gate selects it whenever h2ph.py
  changes. There was no unit test for h2ph.py before; I extended the s12 test instead of adding a test file.
- Plants: 1/1 caught (h2ph-sizeof-rule-removed, handoff/H2PH-SIZEOF-LIMIT-plants.txt).

## Counts (brief: coexist 26 differ -> 0, limits 8 -> 34; system unchanged)
- Before: the release run's hc log (RELEASE-SNAPSHOT-1211A st111 evidence) shows the 26 FAIL lines in coexist only.
- After: NOT measured as hc runs it. A standalone `h2ph.py --include <tree>` on keke's kept hc trees compares only 17
  and 15 headers (229 and 231 skipped), because it is not the hc invocation (no kernel headers). It gives 0 differ
  on both trees. The snapshot ran this same rule as an overlay (diff in the release scratch), which the release
  agent reported as passing.

## Open questions
- None for the rule itself.

## Exact next step
- None. If someone wants the 26 -> 0 / 8 -> 34 numbers measured, rerun the snapshot's hc step on this head.
