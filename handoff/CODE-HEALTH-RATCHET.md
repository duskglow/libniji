# CODE-HEALTH-RATCHET handoff

Branch `task/code-health-ratchet`, stacked on `task/code-health-tool-2` (e032f8525, not landed; next 1ff4cfa16).
Code head fc4511c5a (this note and the report follow it). Jobs on keke (role n2): gate `code-health-ratchet-gate` (direct, `affected: ok`), plants `code-health-ratchet-plants` (6 of 6 CAUGHT), precheck GREEN (37 checks).

## What landed on the branch

- `xtask/src/health/ratchet.rs`: the per-site rules (`per_site`) and the comparison against a base (`against`: area
  counts of long/branchy/deep functions, renamed-copy lines, long lines; `grown_fns`; `huge_files`; `shortcut_pairs`).
  Each finding prints its site, its fix and the accepted-file row that would accept it.
- `cargo xtask health --base <ref>` ends with the findings (exit 1 when any). `precheck` check `health` (merge base
  by `git archive` in a checkout, the primed `~/wl/src/<merge base>` or `--base-src` in a role; without a base only
  the per-site rules run, and that is a finding). `static` clause `health-sites` (per-site rules, base-free).
  Precheck's own static step skips `health-sites` when `health` runs.
- `validation/code-health-accepted.tsv`: 319 library tier functions and 22 memo statics (reason `baseline 1ff4cfa16`;
  the brief's 316 was the prototype's count) and one row for `xtask/src/affected.rs` (huge file, +1 XTASK_TOOLS row).
- 56 allow/expect lints without a reason (49 attributes) carry `reason = "..."`; no lint changed.
- D-X.233 (reserved): rollout. `ratchet::ENFORCED = false`: findings are notes in precheck and static.
- `health` is an XTASK_TOOLS module (its changes select the direct tier); precheck reaches it through
  `main.rs::health_gate`. `validation/code-health.tsv` is in precheck's train-owned list.
- CONTRIBUTING.md "Code health"; CLAUDE.md workflow line.

## Decisions in force

- An accepted row accepts a per-site finding for good, but a change against the base only when the branch adds or
  edits the row (it is not on the base as is), so an accepted function that grows again needs a new reason.
- Tier and memo tags are a library rule; the allow-reason rule covers xtask too.
- Area-count rule: the rise less the contributions of sites a fresh row accepts; red names every unaccepted new or
  grown site of that area and signal (a renamed function can be named next to a real new one).

## For the coordinator (liella-ops; exact changes)

1. `ops/handback.py` `PRECHECK_NO_LINT` += `health`:
   `"cheap,validation,placeholders,train-owned,slice-contract,health,jobs,head"`. Only after this lands on next:
   an older precheck rejects an unknown `--only` name (exit 2).
2. `ops/ci.py` `train_owned_files`: append `validation/code-health.tsv` (like `CODEMAP_TSV`), and the train's
   regeneration adds `cargo xtask health --tsv validation/code-health.tsv` after `codemap --in-place`. The branch does
   not create the file; the first train after the change writes it.
3. The switch: 7 days or 20 landings after landing, whichever is later, set `ENFORCED = true` in
   `xtask/src/health/ratchet.rs` (one line), unless held.

## Evidence

- Demo `code-health-ratchet-demo` (scratch copy of the role tree against it): (a) `grown_fns ld/link.rs::link`
  179 -> 184 lines, (b) `tier_fns_untagged ...::parse_x_short`, (c) `allows_no_reason ...#dead_code`, (d)
  `shortcut_pairs strz/strz_n` 22 -> 23, each with its fix; with an accepted row for (a), only (a) goes. Its third
  step (the tree against itself) failed on the script's empty CARGO_TARGET_DIR. `code-health-ratchet-check3` shows
  that case: `health ok: no gated signal worse than the merge base`.
- The split and next-base case: unit test `a_split_is_green_and_the_improved_base_binds_the_next_branch`.
- The ratchet's first run found 6 sites on this branch itself; all fixed (run_checks lost its static block to
  `static_verdict`, `against` split by rule, lines wrapped), except the accepted affected.rs row.

## Not done / open

- Thresholds unchanged; the note week is meant to show any false red before the switch.
- Untagged tier functions landed on next after 1ff4cfa16 show as notes after merge; add rows or tags then.
