# EBC-PHASE-ATTRIBUTE-2: the two gate4 failures of EBC-PHASE-ATTRIBUTE (D-X.243)

Branch `task/ebc-phase-attribute-2` (stacks on `task/ebc-phase-attribute`, base next 3a05e4b2b). Head: see the
hand-back. The chain's record is still handoff/EBC-PHASE-ATTRIBUTE.md (what the change is, measurements, open
items); this page covers this leg only.

## Fixed
- `hot_text_products::init_startup_state_follows_the_declared_order` (gate4 on keke: `startup-state.tsv` NotFound).
  Cause: `xtask so` wrote the report to `target/product/startup-state.tsv`; the test (and D-X.243) read it from
  the profile's lists directory the products' `.hot-lists` marker names, `target/product/<profile>/`. Now
  `build_archive_locked` writes it to
  `trace_lists_dir(product, profile)` and first removes any earlier build's report (as the generated lists are
  reset), so a stale report never stands in. Plant `report-outside-lists` CAUGHT by that test
  (handoff/EBC-PHASE-ATTRIBUTE-2-plants.txt).

## Not this branch: `heap_meta_products::several_nodes_read_the_node_from_rseq` on keke
- Failure: "the thread on node 1 took a slab placed on node 0". The oracle (crates/core/tests/oracle/rseq_node.c)
  pins a thread to a node-1 CPU; the heap gives it a slab from node 1's pool and the page is placed by first touch.
  Two causes can put the page on node 0: the node read wrong (slab from node 0's pool, already touched at start-up),
  or a node 1 short of memory (the kernel falls back to node 0).
- keke, read after gate4: node 1 Normal zone 68978 free pages against a low watermark of 68554 (274 MB free of
  40 GB); node 1 `numa_foreign` 871151574 (pages meant for node 1 that the kernel put on another node). keke's
  node 1 spills routinely.
- mei (two nodes, node 1 64 GB free): the same test on this head is in the gate (see the hand-back for its result).
- The branch's heap.rs change is the mechanical `phase!` wrap of `NODES` and `RSEQ_NODE` (same types, same
  initial values, both `startup, zeroed`); the node read itself is unchanged.
- No base run on keke: this run's role is mei only. If a base run on keke is still wanted, it needs a keke role.
- Suggestion for the test's owner (not done here): a page-node mismatch on a host whose target node is at its low
  watermark says nothing about the field read; the test could report that case apart instead of failing.

## Rulings applied
- #11288: macro home niji-kernel with the unsafe-audit category `placement`: already in D-X.243 (no change).
- #11213 / #11289: fast-profile counts not judged; the numbers and the unproven ThinLTO explanation are in
  handoff/EBC-PHASE-ATTRIBUTE.md "Measured". No fast-profile bound tripped in this gate.

## Next step
None on this leg if the gate is green: the branch can land (full profile +0, libc.a identical, per the chain record).
