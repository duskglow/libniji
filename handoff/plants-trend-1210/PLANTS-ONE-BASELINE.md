# PLANTS-ONE-BASELINE: one baseline product build per plants run, not one per copy

Id: PLANTS-ONE-BASELINE
Kind: tooling
Priority: 78
Size: M
Host: keke
Model: opus
Effort: high
BUDGET: 140 calls / 220k
Premise: PLANTS-TREND-1210 (handoff/plants-trend-1210.md): the baseline `cargo xtask so` cost 163 job-minutes a day on 12-08..10 (per copy: median 341 s keke, 247 mei, 501 shiki). With two copies, each copy builds the same baseline at the same time. PLANTS-COPIES measured 377 s serial against 564-574 s per copy on a 4-core keke slot. Each is a product-cache miss for two reasons: the warm sync prunes `target/so-cache`, and the products carry a per-copy build tag (`plants-warm-<k>`, docs/plants.md step 4), a key input, so two copies cannot share a set.

## The change

0. Measure first: in one run with `--copies 2` at one head, keep both copies' `target/so-cache/set.key`. Diff them:
   name every line that differs. Then compare the sha256 of the products of both copies. Decision rule: if the only
   differences come from the build tag, one tag for all copies of a role (`plants-warm`) is safe, so go on to step 1.
   If anything else differs (paths, the xtask binary), stop and report what differs.
1. One tag for all copies. The copies share a product cache directory under the run's `--dir`, or copy 1's set is
   restored into copy k. Copy k ≥ 2 waits for copy 1's baseline `so` and restores it: a hit is about 3 s, as in the
   SNAP-20261210 plants logs. The log says `baseline products: restored from copy 1`. If the restore fails, the copy
   builds its own, as today.
2. Check that per-mutant rebuilds stay per copy and correct: a plant in copy 2 after the restore still rebuilds with
   its mutant. Plant the restore (a plant that skips it must be caught), and plant the tag sharing.
3. Measure the saving with `--copies 2` on a keke 4-CPU slot and a shiki slot, before and after, on the same plants
   file: wall and CPU seconds of the baseline phase.

Estimate (not measured): 40-60 job-minutes a day, plus half the baseline CPU on every host.

**Deliverable:** step-0 key diff, the change, plants, before/after table, D- row; docs/plants.md updated.
**JOBS:** gate, plants, measurement jobs (name them).
First line of the hand-back: COMPLETE:, INCOMPLETE: or DO NOT LAND:.
