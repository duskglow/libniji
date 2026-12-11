# EBC-ONE-ENGINE-LINT: one engine per grammar, enforced by visibility and the purity check

Branch `task/ebc-one-engine-lint`, stacked on `task/text-cursor-7` (TEXT-CURSOR not landed yet; role mei:~/w/s1 syncs
with `--base origin/task/text-cursor-7`). Pillar 2 of docs/plans/EFFICIENT-BY-CONSTRUCTION-DESIGN-ANALYSIS.md.

## What the branch does
- **Visibility.** The grammar modules' helpers with no user outside core are `pub(crate)`. In `num::parse`:
  `accumulate`, `digit_of`, `read_integer`, `IntText`, `StrtoInt`, `strto_int`, `strto_i64` and `strto_u64`. In
  `printf`: `float_text_into`, `float_text_general` and `PLAN_CACHE_FMT`. In `pattern::regex`: `NoScratch`,
  `exec_with` and `leading_string`. A boundary call into one fails to compile:
  `error[E0603]: function `read_integer` is private` (plant `boundary-calls-grammar-helper`).
  Nothing else in scanf or fnmatch could narrow: every `pub` item there is used by boundary, legacy, the tests or
  fuzz.
  Two items stay `pub` because legacy calls them (`legacy/src/num_compat.rs`): `parse_i64_short` (the strtol head)
  and `parse_float_head`. These are the shortcuts PERF-NUM-PARSE-CURSOR removes. `parse_i64_short` has a Legacy
  tier-name row.
- **Rules** (`xtask/src/engine_lint.rs`, run at the end of the `purity` step, so in `cargo xtask static` and precheck):
  - `text-loop`: a function in `crates/boundary/src` (strz.rs excepted) that receives C text holds no `loop`, `while`
    or `for`. "Receives C text" means a parameter that is a raw pointer, at any depth, to `c_char`, `i8` or `wchar_t`.
    Not counted as loops: `for<'a>` and `impl .. for`. A loop inside a nested `fn` belongs to that `fn`.
  - `tier-name`: every function named `*_short`, `*_fast`, `*_quick`, `*_simple` or `*_lone` in `crates/*/src` needs
    a row.
  - Rows go in the one list, `bench/waste/measure-sites.tsv`, as kinds `text-loop` and `tier-name`. They are matched
    as a multiset on file, function and kind, and a stale row is red. Each reason starts with one of three words:
    `two-phase-design` (allowed only for tier-name rows under `crates/math/`), `LOCAL(<reason>)` or `Legacy`.
    `LEGACY_ROWS` sets the number of `Legacy` rows per kind (now text-loop 2, tier-name 40). A count above it is red,
    and so is a count below it (lower the constant), so the number can only fall.
  - waste.rs: `production()` (masked text with test-only spans blanked) is now shared by both scans. `measure-sites`
    accepts the two new kinds and leaves them out of its reader matching.
- **Baseline:** 2 text-loop rows (`conv.rs argv`, `runtime.rs start`) and 64 tier-name rows (24 libm
  `two-phase-design`, 40 `Legacy`). The census's 73 included 9 functions in test-only code, which both lints exempt.

## Decisions in force
- Scope is wider than the brief's "core, legacy or boundary": tier names are checked in every `crates/*/src`. The
  brief asked for all 73 to be baselined, and those 73 include libm, ld, rt and mathtools.
- `*const u8` and `*const i32` do not count as C text: boundary code uses both for byte buffers and records. Counting
  them would turn the rule into noise. The cost is that a helper taking text as `*const u8` is not checked.
- Purity hosts the rules, as the brief asks. There is no new static step.

## What the lint does not catch
- A grammar copied inside `core` under a name with no tier suffix. That falls to review and to CODE-HEALTH-BASELINE's
  duplication signal.
- A boundary loop over text passed as a slice or as a reader's result instead of a C pointer.
- Files compiled only under a test or self-test `mod` cfg (`boundary/src/selftest.rs`, `core/src/num/glibc_diff.rs`).
  The scan does not follow the `mod` declaration, so these files are scanned and their tier names hold Legacy rows.

## Jobs (mei, code head a6c61e9e3)
- precheck: GREEN (static, clippy, msrv).
- `ebc-one-engine-lint-gate-2`: rc 0, direct tier. FULL is the train's, because main.rs declares the new module.
- `ebc-one-engine-lint-plants-2`: 8 of 8 CAUGHT (this file's `-plants.txt`). Three plants are the brief's enforcement
  cases: the boundary loop and the core `parse_u32_short` are both caught by `cargo xtask purity`, and the boundary
  `use` of `read_integer` fails with `error[E0603]: function `read_integer` is private`. The other five test the
  lint's own logic.
- Superseded: `-gate` and `-plants` (42636f6c5). That gate hit the guard
  `affected::tests::tool_modules_stay_off_the_product_path`, which led to engine_lint being registered as an audit
  module and to its kind names moving into waste.rs. That plants run caught 8 of 8.

There is no product change: no code path or export changed, so no counts are needed.

## Next step
None for this story. Adopters remove rows: PERF-NUM-PARSE-CURSOR (`parse_i64_short`; lower `LEGACY_ROWS`), and later
the boundary `text-loop` rows.
