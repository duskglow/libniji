# EBC-ONE-ENGINE-LINT: one engine per grammar, enforced by visibility and the purity check

Id: EBC-ONE-ENGINE-LINT
Kind: code
Priority: 78
Size: M
Host: -
Stacks-on: TEXT-CURSOR
Model: opus
Effort: high
BUDGET: 120 tool calls / 250k
Premise: EFFICIENT-BY-CONSTRUCTION pillar 2 (design analysis section 4). Grammars were implemented once per entry shape: three integer parsers in core; the prototype in handoff/efficient-by-construction/proto/ folds them into one, and PERF-NUM-PARSE-CURSOR lands it on TEXT-CURSOR's cursor. A fast path added beside an engine needs a test proving the two agree (`short_path_agrees`). There are 73 tier-named functions (`*_short`, `*_fast`, `*_quick`, `*_simple`, `*_lone`) in 31 files; most are libm's designed two-phase tiers, a few are shortcuts. Nothing in the tree stops a second engine.

## The change
1. **Visibility.** For each grammar module (integer text, float text, printf directives, scanf fields, fnmatch, regex), the `pub` items are the engine entry and its result types; helpers become `pub(crate)` or private. Change only what the modules expose; no behaviour change.
2. **Purity widened.** The `purity` static check (export bodies: conversions and one call) extends to boundary helper functions that receive C text: no `loop`, `while` or `for` over text outside `strz.rs`. Baseline the current offenders as allow-list rows with reason Legacy, in PRECHECK-WASTE-CHECKS's allow-list (one list for all pillars).
3. **Tier names.** A new function named `*_short`, `*_fast`, `*_quick`, `*_simple` or `*_lone` in core, legacy or boundary needs an allow-list row. Baseline today's 73 with reasons: `two-phase-design` (LIBM-DESIGN-ANALYSIS) for libm, Legacy for the rest.

## Enforcement (acceptance criterion: show that the wrong way fails to compile or fails precheck)
- A boundary helper that loops over C text fails `cargo xtask static` (plant).
- A new `parse_*_short` in core fails precheck without a row (plant).
- A boundary call into a grammar helper fails to compile (show the error on a scratch copy).
- State in the hand-back what the lint does not catch: a copied grammar inside core. That is CODE-HEALTH-BASELINE's duplication signal.

## Acceptance
- Static and clippy clean; no export changes (`cargo xtask static` abi checks).
- No product change, so counts are not needed. Say so.

**JOBS:** gate, plants.
