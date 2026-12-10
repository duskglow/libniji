# PLANTS-ONE-BASELINE: one baseline product build per plants run (step 0 stopped the story; ruling #10067)

Branch `task/plants-one-baseline` (from next 611a2680a). Host keke, role n1.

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

## Measured before (baseline phase, keke 4-CPU slot, host load ~75-83)

Cold warm copies (the role's warm copies had been removed): `so ok ... in 942s` (copy 1) and `952s` (copy 2), built
side by side. This is a cold number, not the warm median of the premise (341 s).

## Drafted change (on the branch; xtask unit tests green, job `plants-one-baseline-unit-3`, 67 passed; NOT verified by a gate or plants; do not land before the ruling)

In the green unit test the toy run shows the intended behaviour: in two warm runs copy 2 built only its mutant
(`answer=44`), copy 1 its baseline and mutant; a failed restore and a cold copy 2 (other tag) each built their own
baseline.

- `warm_build_tag()` is `plants-warm` for every warm copy (was `plants-warm-<k>`).
- `Baselines` in `xtask/src/plants.rs`: for each layout two copies or more build, the first (provider) keeps its
  finished set in `<dir>/baseline-products/<layout>` (`so_cache::snapshot`: the product cache's entry format); each
  other copy waits for it and restores it (`so_cache::restore_snapshot`: every file sha256-checked, exactly the listed
  products, manifest rewritten from the restored files and compared byte for byte with the provider's), only when its
  tag equals the provider's; otherwise, or on any failure, it builds its own (`baseline products: not restored ...`).
  It does not go through the cache key, so the key differences above do not block it; its safety rests on the copies
  being content copies with one tag, environment and layout, and on D-X.159 (path-independent products), which step 0
  confirmed for this head.
- Tests: `every_build_of_a_run_gets_one_build_tag` extended (copy 2 restores, its mutant still rebuilds; failed
  restore and differing tags build their own); `so_cache::a_kept_baseline_set_restores_exactly_or_not_at_all`.
- docs/plants.md updated.

## Not done (needs the ruling first)

Plants on the change (restore skipped, tag per copy, tag check dropped, manifest check dropped), the after
measurement on keke and shiki (no shiki role was given to this story), the D- row, the gate.

## Exact next step

If #10067 says proceed: run `cargo xtask plants` with plants on `xtask/src/plants.rs` (`if let Some(p) =
build.then(...)` -> skip; `warm_build_tag()` -> per copy; `Slot::Ready(t) if t == tag` -> `Slot::Ready(_)`) and on
`xtask/src/so_cache.rs` (`if got != want` -> `if false`), cmd `cargo test -p xtask --bin xtask -- plants:: so_cache::`;
then the measurement script (`run_measure.sh`, a role path in its arguments so jobrun records `.tested`) before and
after on a warm role; then the D- row (`ops reserve`).
