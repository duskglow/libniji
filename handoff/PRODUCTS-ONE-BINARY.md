# PRODUCTS-ONE-BINARY: measured; the decision rule is not met in the one-binary form

Branch `task/products-one-binary` (from next 611a2680a). No code change: measurements and this note only.
Host: keke, role n2, every number from the same host under `jobrun` (cgroup CPU accounting; load avg 40-75,
so wall is indicative and the per-unit CPU and unit durations from `cargo --timings` carry the comparison).

## What was measured (jobs `products-one-binary-before`, `-proto2`, `-proto-o0`)

Before (next as is: 73 targets, 60 niji, 12 niji-math, 1 niji-boundary), `cargo test --no-run -p niji -p niji-math
-p niji-boundary --timings`:

| scenario | wall s | user+sys s | product units | product unit-seconds |
|---|---|---|---|---|
| cold (no `target/debug`) | 452 | 1597 | 73 | 331 (niji 240, math 90, boundary 1) |
| touch `crates/core/src/lib.rs` | 454 | 1545 | 73 | 335 |
| touch one product file (`getopt_products.rs`) | 1.9 | 3.3 | 1 | 1.3 |
| touch `tests/support/oracle.rs` | 93 | 336 | 62 | 272 |

Prototype (throwaway `crates/core/tests/products/main.rs`, one `#[path] mod` per niji `*_products.rs`, plus a root
`mod scratch` for the one `crate::scratch` path in `noproc_products.rs`; never committed), niji's 60 files only:

| scenario | merged unit wall s | user+sys s | vs before (niji's 60 units) |
|---|---|---|---|
| cold (deps warm) | 40 | 97 | 240 unit-s -> 40 |
| touch one product file | 39 | 97 | 1.3 -> 39 (30x) |
| touch `support/oracle.rs` | 38 | 94 | 182 unit-s -> 38 |
| opt-level 0 (`--config profile.dev.package.niji.opt-level=0`), cold (deps warm) | 16 | n/a (niji lib rebuilt at O0 in the same run) | 240 unit-s -> 16 |
| opt-level 0, touch one product file | 15 | 19.5 | 1.3 -> 15 (12x) |
| opt-level 0, touch `support/oracle.rs` | 15 | 19.4 | 182 unit-s -> 15 |

The merged unit compiles as one crate at niji's test opt-level (2, GATE-SPEED): incremental compilation does not
save it, every edit to any product file recompiles all 15k lines. Binaries: 60 x ~1.5 MB -> one 4.7 MB.

## Decision (the brief's rule: merge only if per-test selection holds, cold drops, and no warm-gate regression)

* Per-test selection: holds in principle (nextest `binary_id(niji::products) & test(/^dns_products::/)`), but every
  consumer keys on `(crate, target)`: `nextest.rs` (`PRODUCTS_SUFFIX`, `PASS2_PRODUCTS`, `PASS0_ONLY`, pass filters),
  `.config/nextest.toml` (14 `binary(=X_products)` test groups and shard overrides), `affected.rs` (`--test` lists,
  `LAYOUT_TESTS`, test groups, `first_pass_split`), `plants.rs`/`plants/reach.rs`, `so.rs`, `layout*.rs`,
  `startpair.rs`, `cetnote.rs`: ~300 references. That is an L change, not this brief's M.
* Cold: drops (niji part 240 -> 40 unit-seconds; ~200 s of a 1563 unit-second cold build).
* Warm: REGRESSES for any change to a product test file or its own helpers: 1.9 s -> 39 s per affected gate build.
  The rule says no warm regression, so the one-binary form at opt-level 2 does not land.

## Open question / next step (RULING NEEDED)

At opt-level 0 the merged unit costs 15-16 s however it is touched: cold and helper edits get much cheaper (niji
240 -> 16 unit-seconds cold, 182 -> 15 for an `oracle.rs` edit), but a one-file edit is still 1.9 -> 15 s. So no
single-binary form meets "no warm-gate regression". Two ways on, both an owner/coordinator call:

1. (recommended) Relax the rule to "net": a separate test-only package (`crates/products-tests`, its own
   `[profile.dev.package]` at opt-level 0, so niji's lib stays at 2; 17 of the 73 files name a niji crate and keep it
   as a dependency), split into ~6 area binaries of ~10 files (estimate from the O0 numbers: ~3-4 s per one-file
   edit, +1-2 s vs today; not measured). Wins on every lib change (all 73 relink today) and every helper edit. Size L:
   one helper mapping `(crate, target)` to `(package, binary, module prefix)` that every consumer above calls, the
   nextest config rewritten to `binary_id(..) & test(/^<module>::/)`, plants proving the selection.
2. Keep the rule as written: close #169 as measured (no form passes it).

Not measured: the wall of a whole cold build with the merged target (the host's slot queue cost ~40 min per job
today; the unit-seconds above are the comparison).

## Do not redo

The before table (same host, same commit). The prototype script is `proto.sh` in the role's work directory; the
throwaway target is removed by the script itself.
