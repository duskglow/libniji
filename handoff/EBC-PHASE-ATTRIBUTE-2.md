# EBC-PHASE-ATTRIBUTE-2: the two gate4 failures of EBC-PHASE-ATTRIBUTE (D-X.243), and a full-profile fault regression

Branch `task/ebc-phase-attribute-2` (stacks on `task/ebc-phase-attribute`, base next 3a05e4b2b). Head: see the
hand-back. The chain's record is still handoff/EBC-PHASE-ATTRIBUTE.md; this page covers this leg.
Status: DO NOT LAND as is: the full profile takes more page faults than the base (below).

## Fixed (gate green on mei: ebc-phase-attribute-2-gate, 14689 passed, 0 failed)
- `hot_text_products::init_startup_state_follows_the_declared_order` (gate4: `startup-state.tsv` NotFound).
  Cause: `xtask so` wrote the report to `target/product/`; the test (and D-X.243) read it from the profile's lists
  directory the `.hot-lists` marker names, `target/product/<profile>/`. It is now written there; an earlier build's
  report is removed first (as the lists are reset), so a stale one never stands in. Plant `report-outside-lists`
  CAUGHT (handoff/EBC-PHASE-ATTRIBUTE-2-plants.txt, job ebc-phase-attribute-2-plants).

## Not this branch: `heap_meta_products::several_nodes_read_the_node_from_rseq` (red on keke, green on mei)
- The oracle (crates/core/tests/oracle/rseq_node.c) pins a thread to a node-1 CPU and checks the node of the page
  its first block sits on (first touch). keke, read after gate4: node 1 Normal zone 68978 free pages, low watermark
  68554 (274 MB free of 40 GB); node 1 `numa_foreign` 871151574 (allocations meant for node 1 placed elsewhere).
  A node at its watermark puts the page on node 0 whatever the heap reads. On mei (node 1: 64 GB free) the test
  PASSES on this head. The branch's heap change is the mechanical `phase!` wrap of `NODES` and `RSEQ_NODE`.
- No base run on keke (this run's role is mei only). Suggestion for the test's owner: report a mismatch on a target
  node at its low watermark apart instead of failing.

## Found: full-profile page faults regress (judged profile; release ratchet trips)
Same host (mei, Skylake-SP), same command (`NIJI_FULL_PROFILE=1 cargo xtask so`, then
`NIJI_FAULT_BOUNDS=enforce cargo test -p niji-products --test image -- hot_text_products::init_`), base = a clean
worktree at 3a05e4b2b (job ebc-phase-attribute-2-faults-full-base: 38 passed) vs this head (job
ebc-phase-attribute-2-faults-full: 37 passed, 1 failed). Page faults, libniji (the reference):

| probe | base | head |
|---|---|---|
| startup-only (TRUE_RATIO 345) | 10 (29) = 345 | 11 (29) = 380: FAILS under enforce |
| coreutils-shaped | 39 (39) | 42 (39) |
| dynamic, mode tool | 76 (67) | 78 (67) |
| start-up + first localtime_r (and + mktime) | 34 (32) | 35 (32) |
| setlocale + printf | 35 (39) | not reached (the test stops at the first red) |

The fast-profile gate prints the same startup-only 380 as a non-blocking report (it did in gate4 on keke too).
Earlier "full +0" (job ebc-phase-attribute-counts-full) measured instructions and cluster members only.
Cause (inferred, not yet traced): full-profile libc.a code is identical and `.data1`/`.lbss` hold the same 203
objects, so the order inside the clusters is the only difference left. The deleted list ordered the every-start
tier by group: CPU features (13 entries), auxv/vDSO/args/exit (13), heap first allocation (9), initial thread (18),
fork-child state (50), stdio (8), locale and name service (3+5), then getopt (so-only), then first-call groups. The
macro's single `start` tag orders that tier by path, so the groups interleave and the start-up pages change.

## Rulings applied
- #11288: niji-kernel home and the `placement` audit category are already in D-X.243.
- #11213 / #11289: fast-profile instruction numbers and the unproven ThinLTO explanation are in
  handoff/EBC-PHASE-ATTRIBUTE.md "Measured". No CI-enforced bound tripped in the fast gate.

## Next step (exact)
1. Give the start tier ranked sub-phases on the code, as `use.<rank><call>` does for first use, e.g.
   `startup(cpu|aux|heap|thread|fork|stdio|locale)` -> tag `start.<rank><group>` in crates/kernel/src/phase.rs and
   the C `NIJI_PHASE_*` names; xtask/src/coldbss.rs orders by tier, then rank, then path. Assign each declaration
   the group the base list gave it: `git show 3a05e4b2b:crates/libc-so/startup-state.list` (regression reading;
   its `#` group headers precede each group). Do the same for the first-call groups if their order differs.
   Amend D-X.243 (order = tier, group rank, path) with a one-line reason: the groups are touched at different events.
2. Rebuild full on mei and rerun the two fault jobs (labels above, new suffixes): head must equal base on every row.
   If a row still differs, trace `page_faults true` (`tools/hottext/trace_gdb.py`) on both to name the page.
3. Plant: one group rank swapped in the macro; the faults job (enforce) or the STATE-ORDER test must catch it.
4. Direct gate, then hand back; full-profile fault table base vs head in the hand-back.
