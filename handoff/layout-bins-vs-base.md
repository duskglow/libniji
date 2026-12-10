# LAYOUT-BINS-VS-BASE: a red data bin names what grew against next

Branch `task/layout-bins-vs-base` (from next 611a2680a). Decision D-X.222 (amends D-X.138's "Not done").

## What changed

* `xtask/src/binbudget.rs`: `DataBase` (the data plan: per bin, `object` rows keyed by `hottext::key` with the
  bytes the bin counts, and `section` rows with the offset into the unit); `DataBase::of`, `tsv`, `parse`;
  `fmt_data_grown` names objects new or grown and sections that start further into their unit (or are new in the
  bin), largest growth first, at most 10, as `fmt_grown` does for text. `data_verdict` takes `base: Option<&DataBase>`.
* `xtask/src/layout.rs` (`check_window_bins`): data object names are keyed (build-stable); the unnamed bytes are
  named by the key of the addressing function; every full check writes `target/product/<profile>/layout-data-bins.tsv`
  (red or green; not in `target/niji/`, the products the check reads and the verdict cache hashes);
  `NIJI_LAYOUT_BASE_DATA` names a base copy. On keke's build of this branch: 158 rows, hash-free keys, `.bss` 4032
  bytes into its page.
* `layout/contracts.tsv`: the WINDOW-BIN-BYTES reason mentions NIJI_LAYOUT_BASE_DATA.

Tests: `a_red_data_bin_names_what_grew_against_the_base` (D-X.138's `.got` red, from its recorded addresses:
`section .got starts +3768 into its unit (272 -> 4040)`; a grown and a new object; per-bin matching; nothing grown),
`a_data_plan_round_trips_and_rejects_a_malformed_row`.
Plants: `handoff/plants/LAYOUT-BINS-VS-BASE.plants` (10; run 1 had an 11th on a verdict-key exclusion since removed). No recorded link map of a real data-bin red exists in the
repo (the `.map` files are version scripts), so the "real red" is the D-X.138 one, rebuilt from its recorded addresses.

## Decisions in force

* A second file and variable, not a column in `layout-bins.tsv`: `so` writes the text plan; only the check that
  links the probe knows the data objects.
* A cached pass does not rewrite the data plan. The train (`NIJI_TRAIN`) always checks in full, so its copy is
  fresh; locally use `NIJI_LAYOUT_CACHE=0`.

## Ops half (not done here; liella-ops is read-only for this story; agree with the coordinator)

`ops/ci.py` exports **neither** base today (flag #10066). Proposal:
1. After a train lands green, copy the landed head's `target/product/<profile>/layout-bins.tsv` and
   `layout-data-bins.tsv` from the CI role to a stable place (e.g. `~/ci/layout-base/<profile>/`). Copy only after a
   green landing: `target/product/` survives between trains (gate_cmd clears only `target/niji*`), so a red train's
   plan must not become the base.
2. In `gate_cmd`'s `inner`, export each variable only when its file exists (a set variable naming a missing file is
   an error by design):
   `b=~/ci/layout-base/fast; [ -f $b/layout-bins.tsv ] && export NIJI_LAYOUT_BASE_BINS=$b/layout-bins.tsv; [ -f $b/layout-data-bins.tsv ] && export NIJI_LAYOUT_BASE_DATA=$b/layout-data-bins.tsv;`
   (the profile the gate builds; NIJI_* variables are in the verdict cache key, the train does not use the cache).

## Next step

Land on the train. The ops half is LAYOUT-BASE-EXPORT (merged; rulings #10066/#10113).

## Run 2 (LAYOUT-BINS-VS-BASE-2, branch `task/layout-bins-vs-base-2`)

Run 1's train hold: D-X.211 was reserved for PLANTS-RELEASE-TEST-PROFILE. The decision is now D-X.222 (reserved by
`ops reserve`); record renamed, contract reason and handoff/plants records updated; no code change.
`tools/resolve_dx.py` resolves conflict markers only and there was no conflict, so the rename was done by hand.
Precheck green on mei s1; gate and plants rerun on the final head (labels in the report). Do not redo the code.
