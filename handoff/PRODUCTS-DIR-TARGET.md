# PRODUCTS-DIR-TARGET (backlog #70, #6934): MOOT

Branch `task/products-dir-target` on next 611a2680a. The only change is decision record
`records/decisions/D-X/D-X.213.toml` (the train regenerates the plan/07-decisions view). There is no code change and so no plants.

## Decision in force (D-X.213)
`cargo xtask so` keeps its products in `<source>/target/product` and `<source>/target/niji` whatever
`CARGO_TARGET_DIR` says.

The decision rule: change this only if a tool that sets `CARGO_TARGET_DIR` for a products build shares
one source tree between builds. None does:
- xtask plants: `run_logged` removes the variable, so each copy builds inside itself.
- xtask fuzz: the variable points at `<dir>/fuzz`, for the fuzz crate only.
- xtask float_casts: the variable points at `target/float-casts`, for one clippy run; no products.
- liella-ops merge_next.sh: one shared `/dev/shm` target dir, but the generators run in a fresh
  per-branch rsync copy that excludes `target/`, and the copy is removed afterwards.
- liella-ops gate_baseline.sh: does not set the variable.
- The workload base build (`validation/wl_lock.sh` `wl_build_products`) builds in a per-sha
  source tree under the wl lock, then reads that tree's `target/niji`. It depends on the
  in-tree location. The login shell on mei sets no `CARGO_TARGET_DIR`.

Following the variable would create sharing that does not exist today: every merge_next branch would
share one dir, and with `scripts/dev.sh`, so would every checkout. It would also break `wl_lock.sh`.

## Not to redo
The caller survey above, as of next 611a2680a.

## Open
None. Revisit if a tool starts building products in a source tree that it shares or cannot write.

## Next step
Land as it stands.
