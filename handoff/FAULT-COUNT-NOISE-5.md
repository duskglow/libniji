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
