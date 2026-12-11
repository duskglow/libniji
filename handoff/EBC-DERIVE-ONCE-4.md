# EBC-DERIVE-ONCE-4: memo-sites keeps generics whole (continues EBC-DERIVE-ONCE-3)

Branch `task/ebc-derive-once-4` (stacks on `task/ebc-derive-once-3`; head: see the report). Read
`handoff/EBC-DERIVE-ONCE-3.md` and the earlier legs' pages; this page says what changed.

## Review CR-EBC-DERIVE-ONCE-3-R2, blocking 1 (a `,` inside `<...>` ended a part)
- Fixed in the part rule of `xtask/src/memos.rs::scan`. There are two rules, and each one has its own test case and plant:
  - each part counts its `<` and `>` (`Frame::angle`, reset when the part ends; saturating). A `,` ends a part only
    at depth 0. The brackets of `->`, `=>`, `<=` and `>=` are not counted (the token touches a `-`/`=` before it
    or an `=` after it);
  - a part headed `let`, `static` or `type` ends only at `;` or a closed body, never at `,`. This also keeps a closure's
    `|a, b|` whole.
- Known limit, stated in the module doc: a `<` or `<<` comparison before a `,` (a struct-literal field, a match
  arm) joins the next part to its part. Its once is then named by the first field, or `-` for a match arm. Rustfmt is
  not enforced in this repo, so whitespace cannot tell a comparison from a generic. No such row is in the tree.
- `=>` is not counted, as the coordinator asked. Counting it as a closer would split arms after a `<` guard. Not
  done: no generic spans a `=>`, and it changes no row today.
- `finds_each_kind` adds 7 cases, each next to its expected rows: the review's three idioms
  (`OnceLock<HashMap<K, V>>` static, `OnceCell<Result<u8, E>>` let, `LazyLock<Mutex<HashMap<K, V>>>` field), a once
  after a generic comma (`HashMap<K, OnceCell<V>>`), `fn() -> u8` inside generics, a closure, `<=`, and the count
  reset after a closed body.
- Baseline: `cargo xtask memo-sites --list` on the new code gives the same 39 rows as `bench/waste/memo-sites.tsv`
  (diffed on file, kind and name). Nothing was regenerated.
- Review notes (not blocking: walk's silent `read_dir` errors, the long one-line test source, the unread-file
  test that only covers a lex failure) were not done. The coordinator's order was "nothing else".

## Decisions in force
- The memo-sites part rule is as described above. Static checks that read Rust source use `crate::rustlex`.

## State at hand-back
Code head 9af4b61d5 (later commits are handoff only), keke role r5, all green:
- ebc-derive-once-4-gate: `cargo xtask affected --run --base origin/task/ebc-derive-once-3`. Tier Direct: 10
  suites, 842 passed.
- ebc-derive-once-4-plants: handoff/EBC-DERIVE-ONCE-4-plants.txt, 6 CAUGHT. Each one fails the case it targets.
- ebc-derive-once-4-check: the memos tests, memo-sites, clippy and static.
- Superseded: ebc-derive-once-4-test. My script piped `affected --list` into `head` and xtask aborted on the broken
  pipe. Its output showed Direct tier, not FULL, so the gate above replaced it.

## Open / next
- The review notes above, and the earlier legs' open items: the next adopters (`Conventions::of`, `rpmatch`,
  `Time::eras()`, `alt_digit`) and the line-based xtask scanners that could move to `rustlex`.

## Do not redo
- A `,` that ends a part inside `<>`. Telling comparisons from generics by whitespace.
