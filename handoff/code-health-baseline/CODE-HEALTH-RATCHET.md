# CODE-HEALTH-RATCHET: no branch makes the code harder to read without a written reason; improvements tighten by themselves

Id: CODE-HEALTH-RATCHET
Kind: code
Priority: 80
Size: M
Host: -
Stacks-on: CODE-HEALTH-TOOL
Model: opus
Effort: high
BUDGET: 130 tool calls / 220k
Premise: after CODE-HEALTH-TOOL, `cargo xtask health --base <ref>` reports per-crate deltas and new or grown sites by fingerprint, but nothing acts on them: precheck and static have no code-health check, and 55 library allow sites (56 with xtask) carry no reason (CODE-HEALTH-BASELINE, next 7a52806b3).

## Why

Owner 12-10: a clean codebase, and "too much for me to review manually". The pipeline already refuses slower code
(bench rows, layout budgets: over is a regression, under is a level to ratchet). This story does the same for
harder-to-read code, so erosion is refused at the branch, and the owner reads written reasons instead of code.
Design and evidence: docs/plans/CODE-HEALTH-BASELINE.md sections 2 and 5.

## The change

1. **Precheck check `health`** (`xtask/src/precheck.rs`): `cargo xtask health --base <merge-base with origin/next>`.
   Red when, against the base:
   - a crate's count rises for a gated signal: long functions (> 80 lines), branchy (> 25 decisions), deep
     (depth >= 6), renamed-copy lines, lines over 120 characters;
   - a function already over a threshold grows in lines or decisions (matched by fingerprint);
   - a file crosses 2 000 code lines, or one already over grows;
   - a per-site rule breaks: a new `allow`/`expect` without a reason; a new tier-named function without
     `// TIER(<engine it fronts>): <why; the measured row>`; a new memo static without `// MEMO(<inputs it is keyed
     on>): <why>`; a new shortcut pair beside an idiom, or new call sites on its rare side (`strz_n`, `wcsz_n`,
     `strz_opt`, ... until EFFICIENT-BY-CONSTRUCTION pillar 1 retires them).
   Each red names the site and its fix. A site listed in `validation/code-health-accepted.tsv` (signal, fingerprint,
   reason, story) is accepted. Adding a row is the written reason, and reviewers see it in the diff.
2. **`cargo xtask static` clause `health-sites`**: the per-site rules only, base-free (every allow has a reason;
   every tier function and memo static in the accepted file or tagged), so `static` stays independent of git.
   Existing tier functions (316) and memo statics (22) go into the accepted file once, generated, reason
   `baseline 7a52806b3`, so only new ones need tags.
3. **Fix the 56 allow sites without a reason** (mechanical: `reason = "..."` on each, or remove the allow when the
   lint no longer fires).
4. **Train-owned trend view** `validation/code-health.tsv` (`cargo xtask health --tsv`): the train regenerates it at
   each landing (add it to the train-owned list, `ci.train_owned_changes`, through the coordinator for the
   liella-ops side; put the exact change in the handoff). Branches never edit it. It is the panel's data, not a bound.
5. **Rollout**: the check lands as a note (non-blocking verdict line) and turns red after 7 days or 20 landings,
   whichever is later, unless the coordinator holds it. Record the switch as a D-X row (reserve the id with
   `ops reserve`).
6. Docs: a section in CONTRIBUTING.md ("Code health"): the signals, the tags, the accepted file, what a reviewer
   judges instead (tier and memo reasons, name twins, second implementations of one grammar, program-keyed
   justifications). Add one line to CLAUDE.md's workflow block for `cargo xtask health --base origin/next`.

## Acceptance

- Show the wrong way fails: a scratch branch that (a) grows `ld/link.rs::link` by 5 lines, (b) adds
  `fn parse_x_short`, (c) adds `#[allow(dead_code)]` with no reason, (d) adds a call to `strz_n` is red on each, with
  the fix named. The same branch with an accepted row for (a) is green on (a).
- A branch that splits a long function is green, and the next branch's base is the improved count (no file edited).
- Plants through `cargo xtask plants` on the comparison (a rise not detected, a grown function not detected, a tag
  not read).
- `ops handback-check` still passes for an ordinary story (the check is in precheck's list with its verdict line).

**JOBS:** gate (direct tier), plants.
First line of the hand-back: COMPLETE:, INCOMPLETE: or DO NOT LAND:.
