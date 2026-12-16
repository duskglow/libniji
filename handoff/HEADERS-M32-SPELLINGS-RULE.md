# HEADERS-M32-SPELLINGS-RULE handoff

Branch `task/headers-m32-spellings-rule`, on next: its parent task/headers-m32-data-model-2 is in next (merge
c4adcdb8a). Code head b009c5b84. Role keke:~/w/n1 (sync: liella-ops tools/sync_role.sh --base origin/next).

## Done
- emit.rs: `Gen::ilp32_rule` (the D-X.290 data-model rule) runs at the top of `macro_def`, before both the
  macro-spellings.tsv path and the conditional-alias path. Each of those used to return before the rule ran. The
  conditional alias's other branch now also applies the rule to its value.
- Now routed through the rule: every macro-spellings.tsv row and every conditional alias. All of them are narrow or
  not `long`, so their output does not change, except RLIM_INFINITY. It gets a new `long` row in macro-models.tsv
  (type rlim_t): under ILP32 it is `(__LONG_MAX__ * 2UL + 1UL)`; amd64 is unchanged. After the generator change but
  before the row was added, headers-gen failed on RLIM_INFINITY and nothing else. After the row, sys/resource.h is
  the only header that changes.
- Tests: xtask `no_macro_path_bypasses_the_data_model_rule` checks that every wide long macro has an ILP32
  definition, whatever path emits it, and that the tables reach both the value path and the spellings path.
  data_model.py's models unit now also asserts `(type) X == X` (so `(rlim_t) RLIM_INFINITY == RLIM_INFINITY`) next
  to the existing sizeof, value and type checks, for both -m32 and amd64.
- D-X.290 (4) now says the rule holds on every emit path.
- Plants: handoff/HEADERS-M32-SPELLINGS-RULE.plants has 2 plants. Each makes the spellings path skip the rule. One
  must be caught by the generator test, the other by the -m32 data-model check.

## Pending
- keke jobs headers-m32-spellings-rule-gate (affected --run) and headers-m32-spellings-rule-plants were started on
  the synced head b009c5b84. Neither had finished at hand-back. Precheck was not run (out of budget).
- Not yet run: the brief's step 2 check (every header compiles alone in C and C++, amd64 and -m32, -Wall -Werror)
  has no result yet. It is expected to come from the gate's header checks.

## Next step
If either job is red, read ~/logs/headers-m32-spellings-rule-{gate,plants}.log on keke. If both are green, run
precheck with both labels on b009c5b84, then land it on its own (the parent is already in next).
