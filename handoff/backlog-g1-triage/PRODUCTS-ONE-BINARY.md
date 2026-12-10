# PRODUCTS-ONE-BINARY: the *_products test targets build as one binary

Id: PRODUCTS-ONE-BINARY
Kind: code
Priority: 62
Size: M
Host: -
Model: opus
Effort: medium
BUDGET: 120 tool calls / 200k
Premise: backlog #169 (audit M7; the owner wants the binary count down). next 611a2680a has 73 `crates/*/tests/*_products.rs` targets (71 when the item was written). PRODUCTS-HARNESS-SHARED landed the shared harness, but the one-binary story was never briefed. Each target is a separate link in every cold build and a separate nextest binary. Prerequisite from the audit: the direct tier must first be able to select tests by name inside the merged binary, or every product change would run all the product tests. The coordinator has a draft from 11-24: ask for it, and do not assume it is current.

## The change

Measure first on next: cold and warm build time of the product test targets, the link count, and how `cargo xtask affected` selects product tests today. Decision rule: merge only if the direct tier can still select per test (by filtering on the test path) and the cold build time drops measurably with no warm-gate regression. If so, merge the targets into one binary (or a few, by area), keep the test names stable or map them, update the affected classifier, and prove the selection with plants. Before/after table: binaries, cold build s, warm affected gate s, all on the same host.

**Deliverable:** a branch on next, the direct-tier gate, plants on the selection change, the before/after table.

**JOBS:** gate (direct tier), plants on new or changed code, counts.
First line of the hand-back: COMPLETE:, INCOMPLETE: or DO NOT LAND:.
