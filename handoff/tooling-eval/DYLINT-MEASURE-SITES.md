# DYLINT-MEASURE-SITES: find the unbounded-reader sites by name resolution (dylint), not by text matching

Id: DYLINT-MEASURE-SITES
Kind: tooling
Priority: 50
Size: M
Host: keke
Model: opus
Effort: high
BUDGET: 150 tool calls / 260k
Stacks-on: PRECHECK-WASTE-CHECKS-2
Premise: TOOLING-EVAL (handoff/tooling-eval/REPORT.md section 4) ran a 45-line dylint late lint (cargo-dylint 6.5.0,
nightly-2026-10-01) on the precheck-waste-checks tree: it agrees with 499 of the 519 rows of
bench/waste/measure-sites.tsv, names the enclosing function of the 15 macro-body calls the text check records as `?`
(30 generated functions in s16_nameservices.rs), and misses 5 rows only because the default-feature check does not
compile the start-up paths. It ran in 42 s cold and 15 s incremental. The lint resolves a use to its definition, so an
alias, re-export or function-pointer use cannot hide a reader, which text matching cannot promise.

## The change
1. A lint crate in the tree (`tools/lints/measure_sites`, its own rust-toolchain pin, cargo-dylint version pinned in
   docs/toolchain.md and the host tool list), from TOOLING-EVAL's prototype (`handoff/tooling-eval/measure_sites_lint.rs`):
   record every path expression and method call resolving to a reader, with file, enclosing item and
   reader. Run it twice: the default configuration and the product configuration (the features `cargo xtask so`
   builds with), so the start-up paths are seen. Set `DYLINT_TOML` (the driver's own `cargo metadata` fails on our
   manifests otherwise; find and record why, or fix our side if the cause is ours).
2. `waste.rs` measure-sites reads the lint's output instead of its own Rust text scan; the multiset match, the
   SITES reasons, the exemptions (cfg(test), selftest) and the tail-row completeness stay. Retire the text scanner
   (the function finder and call matcher in waste.rs); keep its tests that state behaviour, rewritten against the lint.
3. The macro-body sites: one row per generated function (the lint's view), with the reasons carried over.
4. Precheck: the lint's result is cached on the boundary crate's inputs, like the other precheck steps, so an
   unrelated change pays nothing; report its cold and warm run time.

## Proof
* On the PRECHECK-WASTE-CHECKS-2 tree: the lint's site set equals the updated measure-sites.tsv exactly (both
  configurations), with the 5 start-up rows found.
* Plants: a reader called through a `use ... as` alias, through a function pointer, and in a macro body must each
  produce a site; a site dropped from the tsv must turn precheck red.
* Run time cold and warm on keke, against the text check's time on the same tree.
