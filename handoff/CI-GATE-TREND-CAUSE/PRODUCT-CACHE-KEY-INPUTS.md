# PRODUCT-CACHE-KEY-INPUTS: the product and trace caches are keyed on what the product build reads

Kind: tooling (xtask so_cache)
Size: M
Premise: `set_key` hashes the whole tree and `trace_key` the tree but its Rust sources (xtask/src/so_cache.rs), so
every commit misses both caches. All 26 CI instr logs that print a cache line say `product cache miss`. Measured on
the Skylake-SP host (CI-GATE-TREND-CAUSE, label ci-gate-trend-cause-measure3): after one untracked docs file, the
release product build took 261 s (cargo-libc 0.0 s, libc-archive 200 s: the re-trace and re-link). The identical
tree took 5.2 s (cache hit). A non-product CI train's instr build is 377 s on the instr host. 61% of trains since
11-24 were non-product (GATE-COST-1206).

## The change
1. Measure first, in the gate: on a non-product tree change, do the gate's debug and release product builds miss
   too (`so/total`, the cache lines)? That decides whether the gain is ci-instr only or also the gate.
2. Key both caches on the product inputs only. Prove the list: run a product build under a read trace (strace -f -e
   trace=openat, or the build's own dep-info) and fail a test when a file the build reads is not in the key.
3. Overlaps owe #298 (narrowing NIJI_BUILD_TAG): one story, or #298 first, with the coordinator deciding.

## Proof
Before/after on a docs-only change: `so/total` ~261 s -> under 10 s (Skylake-SP). A plant that edits a product input
missing from the key must make the read-trace test fail.

RULING NEEDED (recommend yes): stale-product risk, a trust question for the build; bounded by the read-trace test.
