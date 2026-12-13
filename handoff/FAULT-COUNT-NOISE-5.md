# FAULT-COUNT-NOISE-5: final leg of the fault-count chain

Branch task/fault-count-noise-5, stacked on task/fault-count-noise-4 (code of 3503f23eb unchanged).

## What this leg did
* Merged origin/next (the earlier gate/plants/release results no longer matched the tree, precheck said so).
* Wrapped one comment in xtask/src/so_cache.rs that the fault_count.h key input had pushed past 120 columns
  (health long_lines red from D-X.233). No behaviour change.
* The header fault_count.h is already a key input (`FAULT_COUNT_H` in so_cache.rs KEY_FILES) with a plant
  (key-no-header, CAUGHT): coordinator note #12174 asked for exactly this.
* Re-ran on the merged head (keke, role n3): gate (direct tier, rc 0), plants 3 of 3 CAUGHT
  (handoff/FAULT-COUNT-NOISE-5-plants.txt), release step (NIJI_FULL_PROFILE=1 so, then hot_text_products; rc 0).

## Cost of the fault-series pinning (coordinator request)
Same host and role, `cargo nextest run -p niji-products --test image`, warm build, three runs each:
* next (4debe9e83, 67 tests): wall 60.25 / 59.45 s, user+sys 195.2 / 197.4 CPU-s (run 1 was a cold build, ignored).
* this head (65 tests): wall 62.14 / 61.10 / 62.46 s, user+sys 205.3 / 203.9 / 206.0 CPU-s.
* Difference about +2 s wall (+3%) and +8 CPU-s (+4%). Confounded: next had 2 more tests than this head
  (this merge is a few commits behind), which would make next slower, so the pinning's cost is not smaller than
  this. Not narrowed: the cost is small, and dropping the pinning would bring back the low/one-off counts.
  A cleaner number needs a gate on this head merged to the same next; the train gives it.

## Not to redo
Probe code, plants file for FAULT-COUNT-NOISE-4, the release re-plan: all done.

## Next step
Land after the train's release step (the direct tier cannot see a traced-set growth, D-X.145).

## Second merge of next and the red it found (INCOMPLETE)
next moved 159 commits during the run (precheck said the first gate/plants tested other content), so next was merged
again (clean). Results on that tree (keke n3):
* plants (fault-count-noise-5-plants2): 3 of 3 CAUGHT.
* gate (fault-count-noise-5-gate2, then -gate3 alone on the host): RED both times, the same test:
  niji-products::image hot_text_products::init_cold_startup_functions_are_grouped (hot_text_products.rs:1391,
  NSCACHE-SECOND-LOOKUP's check): the section of `niji_boundary::nscache::Memory::map_shared` (impl for the legacy
  type) is not in the hot group of the gate's build. Not a count test; not in files this branch changed.
* The same test PASSES alone (`cargo xtask so` then nextest, fast profile) on this head
  (fault-count-noise-5-cold-head) and on origin/next (-cold-next). So it is deterministic in the gate's build and
  not in a plain so build: the gate's trace/group differs. Whether next's own gate shows it is not known:
  `affected --only niji-products` is refused (no such target), and next has no diff to select the test.
* Release step not rerun on the final merge (host time).
Next step: find what the gate's products build does differently from `cargo xtask so` for the p_nss trace
(compare target/niji hot-text.list from both), or see whether the train on next is red there.
The pinning-cost numbers above stand.
