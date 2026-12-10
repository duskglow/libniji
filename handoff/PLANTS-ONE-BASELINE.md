# PLANTS-ONE-BASELINE: one baseline product build per plants run (ready to land; ruling #10172: accept)

Branch `task/plants-one-baseline-3` (run 3; it carries run 2's `task/plants-one-baseline-2`, run 1 was on
`task/plants-one-baseline`). Host keke (Zen 1), roles n1 (run 1), n2 (runs 2 and 3).

**Ruled.** #10172 (= #10067/#10102/#10129): accept the restore by verified copy (sha256 per file, exact listing, manifest
byte for byte, equal tags), never through the cache key; land D-X.216 as is.

## Run 3 (merged next 0f20730ba; CI could not merge: conflict in xtask/src/plants.rs)

- Step 0 on the inherited head 38001c7b6: clippy and static green.
- Merge `0b0dc9b33`: next added SO-MUTANT-PRODUCTS (`Config::narrow`, a plant's partial `so --products` rebuild) and
  the third plants copy. Kept both sides: the Config literals carry `narrow`, `snapshot` and `restore`; `run_copy`
  takes `&Baselines` and computes `narrow` first. `Baselines` already serves any number of copies.
- Interaction checked: a partial rebuild starts only on a finished full set whose `.profile` and manifest have this
  build's tag, profile and toolchain (`so::partial_refused`). The restore puts back both, the manifest with the
  provider's header, so it qualifies. `a_kept_baseline_set_restores_exactly_or_not_at_all` now asserts it; docs/plants.md
  says it. Plant `marker-not-restored` added.
- Proof on the merged code (head 20ae821b8; later commits are handoff files only): precheck GREEN; direct gate
  `plants-one-baseline-3-gate` rc 0; plants `plants-one-baseline-3-plants` 6 of 6 CAUGHT
  (`handoff/PLANTS-ONE-BASELINE-3-plants.txt`).
- End-to-end probe `plants-one-baseline-3-narrow` (`PLANTS-ONE-BASELINE-3/narrow.plants`, `--copies 2`, role's warm
  copies): copy 1 `so ok ... in 241s`, kept 1693 products in 0.2 s; copy 2 `restored from copy 1 (... waited 242s,
  restored in 0.5s)`, then its plant's build `only libc,ld,libs; the other products the baseline's` (partial, on the
  restored set) and CAUGHT. Its rc is 1 only because `holder-extent` SURVIVED in copy 1 (the provider, no restore):
  SO-MUTANT-PRODUCTS recorded that plant as surviving in every run before and after; not this change.
- Premise recheck: the warm baseline `so` on keke is now 241 s (one build, nothing beside it) against the premise's
  341 s median; the saving is still one such build per run whose copies all read the products.
- Next moved again during the run (XTASK-PLANT-BUILD-OPT, a2a79984d: filtered `cargo test -p xtask` commands tried
  with xtask's tests unoptimised). Second merge `ce3fb5796`: both blocks sit at the top of `run_copy`'s baseline loop
  and do not overlap (the restore only for the product build, the unoptimised try only for a command); kept both,
  docs/plants.md keeps both paragraphs. On it: precheck GREEN, direct gate `plants-one-baseline-3-gate-2` rc 0, plants
  `plants-one-baseline-3-plants-3` 6 of 6 CAUGHT (the same six). These are the jobs of the final head; the first gate and plants
  above and the narrow probe ran on the first merge.
- `plants-one-baseline-3-plants-2` was refused at once (the results copy had two stray log lines at its top; fixed in
  bdd6c8a8e); superseded.
- `plants-one-baseline-3-measure` (measure.plants) was stopped by me after 2 min: its commands do not narrow, so it
  proved less than the narrow probe; superseded.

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

- Next step: land (the CI train). Nothing is left in this story.
- Copy 2 now sits idle while copy 1 builds (345 s here). Next gain, not done: let it run the baselines of its plants
  that do not read the products, or plant-file setup, while it waits.
- Not redo: step 0, the plants, the measurement, the merge of next 0f20730ba and its end-to-end probe.
