# SO-MUTANT-PRODUCTS: rebuild only the products a plant's command reads

Id: SO-MUTANT-PRODUCTS
Kind: tooling
Priority: 75
Size: M
Host: mei
Model: opus
Effort: high
BUDGET: 140 calls / 220k
Premise: PLANTS-TREND-1210 (handoff/plants-trend-1210.md): the product rebuild with each mutant cost 285 job-minutes a day on 12-08..10 (48 of 102 jobs; library plants 235). 33 of those 48 jobs ran `cargo test -p <crate> --test <t>`. A rebuild runs all of `cargo xtask so`. On one `crates/boundary` mutant (mei 205 s, keke 478 s) the steps included early-cargo-ld 72/182 s, early-cargo-ldconfig 94/135, early-cargo-localedef 11/127, cargo-libm + libm 80/119, cargo-libresolv 25/40 and layout 17/21, besides the libc chain (early-data, cargo-libc, libc-archive, libc-link: about 100/335 s). `cargo xtask so` has no option to build a subset. `cargo xtask affected` already decides whether a command reads the products (PLANTS-REBUILD-ONLY-NEEDED); this extends that to which products.

## The change

0. Measure (decision rule first): for 5 product-rebuilding plants from 12-08..10, take the `so` step lines of a
   one-mutant rebuild (`NIJI_*` as the plants tool sets them). Reading the tests' sources and affected's product
   reach, list which products each command reads. Rule: proceed only if at least 25% of the median rebuild time is
   spent on products that no command in the sample reads. Otherwise record the result in the saturation register
   and stop.
1. Smallest form first: `cargo xtask so --products <set>` (for example `libc`, `ld`, `libm`, `tools`). It builds that
   set and leaves the other products as the baseline built them. The products' manifest marks which ones are from
   the baseline. `cargo xtask plants` passes the set when affected's reach rule names only those products. Unsure
   means the full build, as today.
2. Trust: a plant whose command reads a product left from the baseline must not pass for that reason. Add a test where
   such a plant is reported (a stale product read is visible in the verdict line), and plant the set selection.
3. Before/after on the 5 plants: rebuild seconds per mutant, and the verdicts unchanged.

Estimate (not measured): 70-115 job-minutes a day (25-40% of the rebuild time).

**Deliverable:** step-0 table, the `--products` option and its use in plants, tests and plants, before/after table,
D- row and docs (docs/plants.md, the so doc).
**JOBS:** gate, plants, measurement jobs.
First line of the hand-back: COMPLETE:, INCOMPLETE: or DO NOT LAND:.
