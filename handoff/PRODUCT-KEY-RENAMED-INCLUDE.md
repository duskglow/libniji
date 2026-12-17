# PRODUCT-KEY-RENAMED-INCLUDE: the product key fails closed on an imported include macro

Branch `task/product-key-renamed-include`; code head `775dabdc1` (handoff commits on top).

## What changed
- `xtask/src/product_key.rs`: `include_at` returns `Include::Other` for an include macro name
  (`include`, `include_str`, `include_bytes`, also in `r#` form) inside a `use` tree. A new helper, `in_use`, walks
  back over use-tree tokens (names, `as`, `::`, `{`, `}`, `,`, `*`) until it reaches `use`. Two adjacent names stop
  the walk unless one of them is `as`. Both callers (`names`, which feeds `closure`, and `crate_files`, which feeds
  `deps`) already turn `Other` into a build error naming `<file>:<line>`. `UNFOLLOWED` now also names the `use` case.
- Any `use` of these macros is refused, renamed or not: `use std::include_str;` and `use x::include_str as inc;`.
  Before, the old test asserted that `use std::include_str;` was no include. It now fails closed. A plain
  `include_str!` call after that import would still be followed, but refusing every import is the simpler rule, and
  nothing in xtask imports an include macro.

## Decisions in force
- Refuse rather than follow the alias. It is the smaller change: following needs a table of aliases per file and
  scope, and glob or re-export imports would still get past it. The brief left the choice to me.

## Tests and proof
- `product_key::tests::imported_include_fails_closed` covers seven use forms × four macro spellings, two negative
  cases, a renamed include in a taken module (`closure` fails at `src/a.rs:1`) and one in a dependency crate (`deps`
  fails at `../crates/p/src/lib.rs:1`). `qualified_include_forms` also gets a negative case for a struct field named
  `include`.
- Plant `renamed-include-skipped` disables the new check (the old behaviour). It is CAUGHT.

## Open questions
- None. Remaining gap, out of scope: a `macro_rules!` wrapper around `include_str!($p)` is `Other` (the path is not
  a literal), so it already fails closed.

## Next step
- None. Ready for review.
