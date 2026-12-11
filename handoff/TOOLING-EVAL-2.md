# TOOLING-EVAL-2 handoff (planning; no new work, by coordinator note)

Branch `task/tooling-eval-2`, stacked on `task/tooling-eval` (same content plus this note and the report json).

## What this run did
* Step 0 on the inherited head (6db5547eb), foreground in role n4 on keke: `cargo xtask clippy` rc 0,
  `cargo xtask static` rc 0. Nothing was left red.
* A COORDINATOR NOTE (05:06Z) said the evaluation is complete, the owner approved the two adoptions
  (DYLINT-MEASURE-SITES, MUTANTS-IN-DIFF-ADVISORY), and the previous red was only the privacy refusal. It said to
  hand back DO NOT LAND with no new work, so nothing else was done.

## Decisions in force
The verdicts and rulings in `handoff/TOOLING-EVAL.md` and `handoff/tooling-eval/REPORT.md` (#10631-#10633).

## Open questions (carried, not worked on)
* Versions and licences in REPORT.md are the ones the installed tools reported plus the projects' published licences
  from memory. They were not checked online. A submitter of the two adopted briefs should confirm them, for example
  with `cargo info cargo-mutants` / `cargo info cargo-dylint` (cargo's own client, no personal data in requests).
* Why dylint's driver `cargo metadata` fails without `DYLINT_TOML` (left to DYLINT-MEASURE-SITES).

## Not to redo
Everything in `handoff/TOOLING-EVAL.md` "Not to redo".

## Next step
None for this chain. The two adopted briefs are queued by the coordinator.
