# DYLINT-MEASURE-SITES handoff

Branch `task/dylint-measure-sites`; code head ccaa560fa (later commits: this note and the report). Role keke:~/w/r2.
Jobs on the final head: keke dylint-measure-sites-gate3 (direct gate, green: 913 tests, clippy, static),
dylint-measure-sites-plants3 (7 plants; was running at hand-back). Superseded: -gate2 (clippy collapsible_if, fixed),
-plants2 (old head; ended), -gate/-plants/-try3 (older tree; ended).

## Done
- `tools/lints/measure_sites`: dylint late lint (nightly-2026-10-01 + rustc-dev; cargo-dylint/dylint-link 6.5.0,
  pinned in docs/toolchain.md section 9), `Cargo.lock` committed. One warning per reader use resolved to its
  definition (path expressions and method calls, so `use .. as`, function pointers and macro bodies count), message
  `measure-site|func|export|kind|written-at`. Exempt: uncompiled code and the arm of a false `if cfg!(..)`. Fixture
  crate `tools/lints/measure_sites/fixture`.
- `xtask/src/site_lint.rs`: runs the lint for the default configuration and each product manifest's niji-boundary
  features (runtime, libm, libresolv, ld, localedef), takes the union and stores it in
  `target/site-lint/<lint>.<key16>.result`. The key covers the boundary sources (minus tests/examples/benches), the
  lint dir, the product manifests, Cargo.lock, Cargo.toml and the cargo-dylint version. `NIJI_SITE_LINT_CACHE=0` or
  `NIJI_TRAIN` always runs the lint.
- `waste.rs`: text scanner retired; `sites_of`/`tree_sites` read the lint. Multiset match, SITES reasons, exemptions
  and tail-row completeness kept. measure-sites.tsv: the 15 `?` macro-body rows became 30, one per generated
  function. limits.tsv: 26 `norow` lines for the macro-body exports.
- D-X.247 lives in records/decisions/D-X/D-X.247.toml; the tracked table is train-owned (records-gen).
- DYLINT_TOML cause (ours): `crates/Cargo.toml` lacked charmaps, collate-root and products in `exclude`. Fixed, and
  the remap.rs test now checks that every crate is listed. No DYLINT_TOML needed. D-X.247.

## Measured (keke, job dylint-measure-sites-try4, RAM copy of the role at 8a6689236; the final head adds only two
clippy let-chains, the decision record and the plants regexes)
- `cargo xtask measure-sites`: cold 221 s (lint library build + 6 configurations), stored 0.85 s, warm (one
  boundary file changed) 102 s, restored 0.8 s; 458 reader uses, all matched (base text check: 443; +15 = the
  `?` rows split per function). Base text check on 3a05e4b2b: 1.25 s / 0.99 s.
- Tests site_lint/waste/remap product: 15 passed.

## Open
- RULING NEEDED (infra): every host that runs `cargo xtask static` (CI train, gate hosts) needs cargo-dylint 6.5.0
  plus nightly-2026-10-01 rustc-dev, or measure-sites is red there (by design, with the install command). The host
  tool list is in liella-ops (read-only here).
- Cost: a boundary change costs ~100 s of precheck instead of ~1 s (6 configurations checked one after another in
  one build dir). Next step if this matters: parallel configurations in separate build dirs, or fewer configurations
  (the extra sites come only from runtime and libm).
- Coordinator spike (analysis only): memo-sites `static`/`type` kinds are name rules, which clippy's
  disallowed-types cannot express. `once` is type-based and could be expressed, but its allow-list would be an
  in-source `#[expect]`. Recommendation: move memo-sites as a whole onto this dylint family (one record format,
  one TSV allow-list).

## Next step
Land after the train's FULL gate; then the memo-sites port onto the lint family (a new story).
