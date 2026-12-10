# CODE-HEALTH-BASELINE handoff

Branch `task/code-health-baseline`, based on next 7a52806b3. Kind: planning. No library or tool change.

## What landed on the branch

- `docs/plans/CODE-HEALTH-BASELINE.md`: the signals (kept and gated, kept per site, reported for a reviewer,
  dropped, each with why), the baseline on 7a52806b3 per crate, the hot spots by crate, the enforcement design
  (base-relative precheck ratchet + accepted file + train-owned trend view) and the owner panel.
- `handoff/code-health-baseline/measure.py`: the measurement prototype (Python, reads `crates/` and `xtask/`, about
  60 s, writes health.json and summary.txt). Job `code-health-baseline-measure-s` on mei ran it on role s4 (the
  summary is in that job's log).
- Briefs (strict headers checked with `ops.brief.parse_header(strict=True)`): `CODE-HEALTH-TOOL` (code, the xtask
  port), `CODE-HEALTH-RATCHET` (code, stacks on the tool: precheck check, static clause, fix the 56 reasonless
  allows, train-owned `validation/code-health.tsv`), `CODE-HEALTH-PANEL` (ops, stacks on the ratchet).
- `handoff/code-health-baseline/EBC-FEED.md`: the hot spots for EFFICIENT-BY-CONSTRUCTION, each under the pillar
  that retires it, plus what no pillar retires (xtask size, long library functions, the regex oracle question).

## Decisions in force (mine, local; the coordinator may overrule)

- Gate on the base (merge base), not on a hand-kept bound: improvements tighten without a file edit, and parallel
  branches have nothing to conflict on. The tsv is a trend record only.
- Per-function ratchet besides per-crate counts: a function already over a threshold may not grow.
- Tier functions and memo statics: a tag (`TIER(...)` / `MEMO(...)`) on new ones, not a count ceiling. The name alone
  cannot tell delegation from re-implementation. Existing ones are grandfathered in the accepted file.
- Dropped: crate dependency direction (Cargo already enforces it; measured graph matches the intended layering),
  comment density, raw counts, a new unsafe gate (unsafe-audit exists).
- History narration in comments: reported only. Changing the house style is the coordinator's or owner's call.

## Numbers (library, non-test, non-generated, 7a52806b3)

153 996 code lines, 13 853 functions; 44 over 80 lines, 100 over 25 decisions, 49 nested 6 deep; 1 543 renamed-copy
lines (1.5 %); 3 525 lines over 120 characters; 55 of 1 659 allow sites without a reason; 316 tier functions; 22 memo
statics. xtask: 41 744 lines, 33 long functions, 71 branchy ones, 4 100 long lines, 8 files over 2 000 lines in the
whole tree (5 in xtask).

## Open questions

- Thresholds (80 lines, 25 decisions, depth 6, 120 characters, 12-line windows) are first choices. CODE-HEALTH-TOOL
  must check precision on the top sites before the ratchet goes red.
- `core/pattern/regex_oracle/` (frozen verbatim engine copy as a test oracle): a reviewer question, listed in the
  feed.
- An XTASK-SPLIT story (tool code is the worst area by every size signal) is suggested, not briefed.

## Do not redo

- The prototype's three fixed false-positive sources: `extern "C"` blanked by the stripper (exports looked
  unreferenced), in-file `#[cfg(test)]` modules (with attributes between `cfg(test)` and `mod`) counted as library
  code, and generated callers (`s10_math_gen.rs`) not counted as references.

## Exact next step

Submit CODE-HEALTH-TOOL; then CODE-HEALTH-RATCHET (stacks on it); then CODE-HEALTH-PANEL. Pass EBC-FEED.md to
EFFICIENT-BY-CONSTRUCTION.
