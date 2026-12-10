# PRODUCTS-DIR-TARGET: product builds honour CARGO_TARGET_DIR, or the tools stop relying on it

Id: PRODUCTS-DIR-TARGET
Kind: code
Priority: 50
Size: S
Host: -
Model: opus
Effort: medium
BUDGET: 60 tool calls / 100k
Premise: backlog #70 (#6934): a base products build with CARGO_TARGET_DIR set still wrote target/product/fast into the primed base source tree. On next 611a2680a, `xtask/src/so.rs` still builds into `root.join("target/product")` at 10 sites (2232, 2600, 2835, 2887, 3001, 3017, 3180, 3253, 4049, 4350). xtask/src/plants.rs, fuzz.rs and float_casts.rs set CARGO_TARGET_DIR. Not checked: whether any current tool shares a read-only base source tree.

## The change

Decision rule first: list the callers that set CARGO_TARGET_DIR for a products build (xtask plants, fuzz and float_casts; liella-ops tools/merge_next.sh and gate_baseline.sh). If none of them shares a source tree between builds, record that in a D-row and close the item as MOOT. Otherwise derive the product dir from CARGO_TARGET_DIR (one helper used at every site), with a test that a build with CARGO_TARGET_DIR set writes nothing under the source tree's target/.

**Deliverable:** a branch on next with the decision row (and the change, if needed), the gate, plants if code changed.

**JOBS:** gate (direct tier), plants on new or changed code.
First line of the hand-back: COMPLETE:, INCOMPLETE: or DO NOT LAND:.
