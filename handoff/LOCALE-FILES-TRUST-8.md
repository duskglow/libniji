# LOCALE-FILES-TRUST-8 handoff (merge-only leg)

Branch task/locale-files-trust-8 (continues task/locale-files-trust-7; trust code approved at round 5).

## What was done
- Merged origin/next. One conflict, crates/boundary/src/ld/trusted.rs (imports). Kept this branch's shared
  `open_judged` open path and next's cache-binding guard (`soname_of_view`, `report_binding`, `Reason`
  re-export). `report_binding` uses `crate::trusted::identity` (now `pub(crate)`), so there is one copy.
- No other change.

## Verified on the merged head
- clippy, `cargo xtask static`: clean.
- plants (handoff/LOCALE-FILES-TRUST-7-plants.txt, the planner spread): 2/2 caught.
- release layout check (`NIJI_FULL_PROFILE=1 cargo xtask so`): tool 2/2, every mode at budget.
- gate: the one red, `hot_text_products::init_dynamic_empty_main_stays_within_its_instruction_bound`
  (13517 of 13467), fails the same on a clean origin/next (13518): pre-existing, not from this branch.
  Everything else passed (14759 tests, 167 conformance).
- gate and gate2 (16G cap) were SIGTERMed (rc 143) with peak memory at the cap, no test failed; gate3 ran with a
  24G cap.

## Not redone
Trust code, planner spread, plants.

## Next step
Land. The instruction-bound red on next is for its own story.
