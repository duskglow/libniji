# DYLINT-MEASURE-SITES handoff (refresh 1)

Branch `task/dylint-measure-sites`, head after this note's commit (code head 7f31187d7). Role keke:~/w/r2.

## Done (committed, pushed)
- `tools/lints/measure_sites`: dylint late lint (nightly-2026-10-01 + rustc-dev; cargo-dylint/dylint-link 6.5.0
  installed on keke, `~/.cargo/bin`), `Cargo.lock` committed. One warning per reader use, message
  `measure-site|func|export|kind|written-at` (`|`: rustc's short format turns a tab into spaces). Exempt: uncompiled
  code and the arm of a false `if cfg!(..)`. Fixture `tools/lints/measure_sites/fixture` (crate named niji-boundary).
- `xtask/src/site_lint.rs`: runs the lint per configuration (default + each product manifest's niji-boundary
  features: runtime, libm, libresolv, ld, localedef), unions, stores `target/site-lint/<lint>.<key16>.result`
  (key: boundary sources minus tests/examples/benches, the lint dir, product manifests, Cargo.lock, Cargo.toml,
  cargo-dylint version); build dir `target/site-lint/build-<lintkey16>` (old ones removed). `NIJI_SITE_LINT_CACHE=0`
  / `NIJI_TRAIN` always run.
- `waste.rs`: scanner (`scan`, `readers_in`, `fn_name`, `ident_before`) retired; `sites_of` + `tree_sites` read the
  lint; `production`/`mask`/`exempt_spans` stay (engine_lint.rs uses them). measure-sites.tsv: 15 `?` rows ->
  30 per generated function (SEED reason carried). limits.tsv: 26 `norow` SEED lines for the macro-body exports
  (the lint names them; the text scan could not).
- DYLINT_TOML cause was ours: `crates/Cargo.toml` (product workspace) lacked charmaps, collate-root, products in
  `exclude`; fixed, and `remap.rs` test `product_path_packages_lie_inside_the_product_workspace` now checks every
  crate is listed. No DYLINT_TOML needed.
- docs/toolchain.md section 9; D-X.247; plants file `handoff/DYLINT-MEASURE-SITES-plants.txt` (7 plants).

## Measured (keke, before the last fixes; times include slot-queue waits inside jobs, so upper bounds)
- Union over 6 configs vs measure-sites.tsv on next 3a05e4b2b: equal except the 15 `?` rows (-> 30 named); the 5
  start-up rows found (4 only in `runtime`, `conv.rs env_value_text` only in `libm`). Lint alone: 154 s cold all six
  configs (48 s first, ~20 s each after); `cargo xtask measure-sites` 222 s cold (lint lib build + 6 configs), 100 s
  warm (one boundary file changed); stored result: not yet measured (the lock-file key bug, now fixed).
- Fixture test: every expectation matched except two expected line numbers (fixed in 7f31187d7, not rerun).

## Not done / next step (exact)
1. keke r2 was BUSY: my queued jobs `dylint-measure-sites-plants`, `-gate`, `-try3` (queued on the OLD tree, before
   7f31187d7) are SUPERSEDED: end them (`~/bin/kill-label <label>`), sync, then run
   `~/work/dylint-measure-sites/try.sh` as jobrun `dylint-measure-sites-try4` (cold/stored/warm/restored timings,
   the tests, and the base text check's time from `~/wl/src/3a05e4b2...`), then plants
   (`cargo xtask plants handoff/DYLINT-MEASURE-SITES-plants.txt --dir /dev/shm/claude/DYLINT-MEASURE-SITES/plants-2`)
   and the direct gate, then `cargo xtask precheck --jobs <labels> --head <sha>`, clippy.
2. If measure-sites still reports missing exports or stale norow lines, the full list is in the job's
   `/tmp/dms-cold.txt` on keke.
3. Infra before landing (RULING NEEDED): every host that runs `cargo xtask static` (CI train, gate hosts) needs
   cargo-dylint 6.5.0 + nightly-2026-10-01 rustc-dev, or measure-sites is red there (by design, with the install
   command). The host tool list lives in liella-ops (read-only for this story).
4. Coordinator spike (clippy disallowed-types for memo-sites): analysis only, not run. memo-sites `static` and `type`
   kinds are name rules (a static named *CACHE*/*MEMO*, a type named *Memo/*Cache): disallowed-types cannot express
   them. `once` is type-based (core::cell::OnceCell/LazyCell, std::sync::OnceLock/LazyLock), so disallowed-types
   would find it, including through `type LazyCache = OnceCell<..>`. But its allow-list is an in-source
   `#[expect(clippy::disallowed_types)]`, not the TSV. Recommendation: move memo-sites as a whole onto this dylint
   family (one record format, one TSV allow-list). Don't split it between clippy and dylint.
5. Informational: kill-mine r2 --kill ended a snapval `snap-t-a-1 test` job (pid 3416568) whose cwd was ~/w/r2;
   flagged #11258.
