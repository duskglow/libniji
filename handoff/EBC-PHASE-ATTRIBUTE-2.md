# EBC-PHASE-ATTRIBUTE-2: the two gate4 failures of EBC-PHASE-ATTRIBUTE (D-X.243), and the full-profile faults

Branch `task/ebc-phase-attribute-2` (stacks on `task/ebc-phase-attribute`, base next 3a05e4b2b). Head: see the
hand-back. The chain's record is still handoff/EBC-PHASE-ATTRIBUTE.md; this page covers this story (two legs).

## Leg 1 (done; do not redo)
- `hot_text_products::init_startup_state_follows_the_declared_order` (gate4: `startup-state.tsv` NotFound): `xtask so`
  now writes the report into the profile's lists directory (`target/product/<profile>/`), removing an earlier one
  first. Plant `report-outside-lists` CAUGHT (handoff/EBC-PHASE-ATTRIBUTE-2-plants.txt).
- `heap_meta_products::several_nodes_read_the_node_from_rseq` (red on keke, green on mei): keke's node 1 sat at its
  low watermark (first touch lands on node 0 whatever the heap reads); not this branch. Suggestion for the test's
  owner: report a mismatch on a node at its low watermark apart instead of failing.

## Leg 2: full-profile page faults restored to the base's
Cause 1: the deleted list ordered the every-start tier by group; the single `start` tag ordered it by path, so the
groups interleaved. Fix: `phase! { startup(<group>) .. }` with groups `cpu aux heap thread fork stdio locale`
(tag `start.<rank><group>`, crates/kernel/src/phase.rs; C/asm twins `start.2aux`, `start.4thread`); each
declaration takes the group the base list gave it; `phase_of` refuses an unranked start tag.
Cause 2: within a tag, path order put gettext's page-aligned `intl::RESOLVED` (4096 B) between the catalog state's
small objects, pushing R_LAST/R_NEXT/R_PREV/STRINGS onto another page (tool-mode probes call bindtextdomain).
Fix: a section aligned to a page or more goes last in its tag (xtask/src/coldbss.rs `state_order`), a rule, not a
rank. The STATE-ORDER products test matched paths after one tag part; it now takes the path after both.
D-X.243 amended (order = tier, tag rank, page-aligned last, path, section name; with the measured reasons).

Full profile, mei (Skylake-SP), `NIJI_FULL_PROFILE=1 cargo xtask so` then `NIJI_FAULT_BOUNDS=enforce cargo test
-p niji-products --test image -- hot_text_products::init_`. Page faults libniji (reference):

| probe | base 3a05e4b2b | leg 1 head | groups only (faults-full2) | final (faults-full3) |
|---|---|---|---|---|
| startup-only | 10 (29) | 11 (29) FAIL | 10 | 10 |
| coreutils-shaped | 39 (39) | 42 | 41 | 39 |
| dynamic true / locale / tool | 49 / 71 / 76 | 78 tool | 49 / 71 / 78 | 49 / 71 / 76 |
| localtime_r, + mktime | 34, 34 (32) | 35 | 34, 34 | 34, 34 |
| setlocale + printf | 35 (39) | not reached | 35 | 35 |
| fork child; every data phase | 5 (7); 5 of 5 | | 5; 5 of 5 | 5; 5 of 5 |
faults-full3: 38 passed, 0 failed (STATE-ORDER included), on 0efd8cf12; the final head adds only a doc line in
phase.rs and the plants file.

## Rulings applied
#11288 (niji-kernel home, `placement` audit category) and #11213/#11289 (fast profile not judged; its numbers and
the unproven ThinLTO explanation in handoff/EBC-PHASE-ATTRIBUTE.md "Measured").

## Plants (full profile, mei)
- handoff/EBC-PHASE-ATTRIBUTE-2-plants-2.txt (job ebc-phase-attribute-2-plants7; plants4 before the swap was retired): start-rank-ignored CAUGHT,
  page-aligned-by-path CAUGHT (coldbss unit test); start-heap-locale-swapped SURVIVED: setlocale + printf 35 -> 36,
  inside that row's headroom (one swap need not cost a page under a bound with headroom).
- handoff/EBC-PHASE-ATTRIBUTE-2-plants-3.txt (job ebc-phase-attribute-2-plants6): start-ranks-collapsed (every group
  one rank, the single-tag order) CAUGHT: startup-only 11 faults, TRUE_RATIO under enforce.
- plants3 never ran a plant: the warm copy's xtask failed to link (undefined hidden `anon.*.llvm.*`) after I ended
  plants2 mid-compile; `cargo clean -p xtask` in the warm copy fixed it (plants4).

## Next step
Land: direct gate ebc-phase-attribute-2-gate3 green (13787 passed, conformance 160), plants7 and plants6 all CAUGHT.
