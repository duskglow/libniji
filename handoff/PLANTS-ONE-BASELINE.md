# PLANTS-ONE-BASELINE: one baseline product build per plants run (done on PLANTS-ONE-BASELINE-2; lands on a yes to ruling #10129)

Branch `task/plants-one-baseline-2` (run 1 on `task/plants-one-baseline`; both from next 611a2680a, no merge of
next). Host keke (Zen 1), roles n1 (run 1) and n2 (run 2).

**Ruling still open.** Step 0's stop rule fired in run 1 (below). Run 2 started with #10067/#10102 open and no coordinator
note, flagged #10129 (recommend proceed) and finished the work that does not depend on the answer: clippy fix, plants,
direct gate, measurement. Land only on a yes; on a no, the drafted restore is the part to drop (the one-tag change
alone does not share anything).

## Step 0: what differs between two copies of one run (done, measured)

Job `plants-one-baseline-before-1` (keke, `--copies 2`, next 611a2680a, `measure.plants` below: two plants that rebuild
the products with their mutant, one per copy). After the run each copy ran `cargo xtask so` again on its unmutated tree
with its own tag and layout (both cache misses: the script's `cargo` is the rustup proxy, whose variables are key
inputs; both copies rebuilt alike). `PLANTS-ONE-BASELINE/step0-set-key.diff` is the full `set.key` diff.

| key line(s) differing, copy-1 vs copy-2 | cause |
|---|---|
| `env NIJI_PLANTS_BUILD_TAG` (host and version sections) | the build tag (`plants-warm-1` / `-2`) |
| `flags root <copy dir>` | the copy's path |
| `env CARGO_MANIFEST_DIR`, `CARGO_MANIFEST_PATH`, `LD_LIBRARY_PATH` (x2) | `cargo run` sets them to the copy's path |
| 12 `probes probe ...` lines | `cc -E` output carries the copy's path in its line markers |
| `host checker` (and its `version tool checker` line) | the xtask binary built in each copy differs (f5fc0b28 vs 58f81504) |

Products (`target/niji`, 1690 files): 1687 byte-identical. `ld-linux-x86-64.so.2`, `libc.so.6` and
`niji-owner/libc-owner.so` differ in 21 bytes each: one byte of the tag string (`plants-warm-1` vs `-2`) and the
20-byte GNU build-id, a hash over it. The manifests differ only in the `tag` line and those three files' sums.

**Decision rule of the brief:** "If anything else differs (paths, the xtask binary), stop and report what differs."
The key differs by paths and by the xtask binary, so the story stopped here and asked for a ruling (#10067). The
products themselves differ only by the tag.

## Run 1 cold before (baseline phase, keke 4-CPU slot, host load ~75-83)

Cold warm copies (the role's warm copies had been removed): `so ok ... in 942s` (copy 1) and `952s` (copy 2), built
side by side. This is a cold number, not the warm median of the premise (341 s).

## The change (D-X.216, amends D-X.182)

- `warm_build_tag()` is `plants-warm` for every warm copy (was `plants-warm-<k>`).
- `Baselines` in `xtask/src/plants.rs`: for each layout two copies or more build, the first (provider) keeps its finished
  set in `<dir>/baseline-products/<layout>` (`so_cache::snapshot`); each other copy waits and restores it
  (`so_cache::restore_snapshot`: every file sha256-checked, exactly the listed products, manifest rewritten and compared
  byte for byte), only when its tag equals the provider's; otherwise, or on any failure, it builds its own. Never goes
  through the cache key, so the key differences of step 0 do not matter; per-mutant rebuilds stay per copy.
- Run 2 fixed the inherited clippy red (`manual_inspect` in `Sets::store`).
- Tests: `every_build_of_a_run_gets_one_build_tag` (extended), `so_cache::a_kept_baseline_set_restores_exactly_or_not_at_all`.

## Proof (run 2, keke role n2, head of the code: e12c6e28e)

- Clippy, static, precheck green. Direct gate `plants-one-baseline-2-gate` rc 0 (affected: "FULL: the train's", the
  xtask bounded set).
- Plants `plants-one-baseline-2-plants` (`handoff/PLANTS-ONE-BASELINE-2-plants.txt`): 5 of 5 CAUGHT (restore skipped,
  tag per copy, tag check dropped, manifest check dropped, a failed restore left finished).

## Measured (keke, 4-CPU job slot, `--copies 2`, `PLANTS-ONE-BASELINE/measure.plants`: two product-rebuilding plants)

Before = next's code (the merge base 611a2680a, a copy of its tree with warm copies of its own); after = this head, with
warm copies of its own. A script in the job directory ran `cargo xtask plants ... --copies 2 --warm <own dir>`. Run 1 of
each warmed the copies (before and after side by side, not compared); run 2 of each ran alone and is the measurement.
Verdicts identical (2 of 2 CAUGHT) in all four.

| run | baseline `so` per copy | copy 2 | job wall s | job CPU s |
|---|---|---|---|---|
| before-2 (warm) | 484 / 496 (side by side) | builds its own | 1180.5 | 4345.9 |
| after-2 (warm) | 345 (copy 1 only) | restored in 0.5 s after waiting 345 s | 1081.1 | 3563.7 |
| change | one build fewer | | -99 (-8 %) | -782 (-18 %) |
| before-1 (warming, cold) | 870 / 852 | builds its own | 1751.1 | 6393.6 |
| after-1 (warming, cold) | 540 | restored in 0.5 s | 1515.4 | 5066.1 |

One pair, on a shared host (load average 6-16 while they ran): the CPU difference is the robust number (about one
baseline build); the wall gain comes from the build no longer sharing 4 CPUs with a second one. Not measured: a shiki
slot (this story had no shiki role).

## Open / next

- Ruling #10129 (= #10067/#10102): proceed with the verified-copy restore that bypasses the key? Recommend yes.
- Copy 2 now sits idle while copy 1 builds (345 s here). Next gain, not done: let it run the baselines of its plants
  that do not read the products, or plant-file setup, while it waits.
- Not redo: step 0, the plants, the measurement.
