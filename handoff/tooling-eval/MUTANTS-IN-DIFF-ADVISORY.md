# MUTANTS-IN-DIFF-ADVISORY: cargo-mutants on a story's Rust diff as a survivors report beside the plants

Id: MUTANTS-IN-DIFF-ADVISORY
Kind: tooling
Priority: 50
Size: M
Host: keke
Model: opus
Effort: high
BUDGET: 150 tool calls / 260k
Premise: TOOLING-EVAL (handoff/tooling-eval/REPORT.md section 1) replayed two landed stories with cargo-mutants 27.1.0
`--in-diff`: UNWIND-EXIT-COST-2 generated 42 mutants against its 7 hand plants, and the run found surviving mutants
(for example `replace < with <= in Object::scan`, `replace match guard at == addr with false in cie_kept`) and mutants
that hang the tests: mutations the hand plants did not make (398 was planted only in the other direction). Only 1 of the 7 hand plants has an exact generated twin, it
cannot run product-level commands, and each mutant costs a 93 to 100 s rebuild (the unwind replay took 3.5 to 6 times its plants jobs),
so it supplements the plants and runs off the gate path.

## The change
1. `cargo xtask mutants --base origin/next [--shard k/n] [--dir <new RAM dir>]`: runs `cargo mutants --in-diff` on the
   branch's diff of Rust library and xtask sources only (no csys, no generated files), per changed crate, with the
   test command the affected tier selects for that crate, `--timeout 600` (the plants rule), `--in-place` in a warm
   copy made the way `cargo xtask plants` makes its copies (reuse `copies.rs`; do not write a second copy mechanism).
2. Output: the MISSED and TIMEOUT mutants with file:line and operator, as a report the author answers in the
   hand-back (a new test, a plant, or `equivalent:<reason>`), never a red: survivors are advice, not a gate.
3. Retire: nothing in plants.rs (the plants stay required: product-level and data-flow mutations have no cargo-mutants
   form). Retire the hand-written operator plants this makes redundant: a plants file line whose mutation equals a
   generated mutant (same file, line and operator) may be dropped when the mutant is CAUGHT in the report; say so in
   docs/plants.md.
4. Pin cargo-mutants by version in docs/toolchain.md and the host tool list; record the decision as a D- row.

## Proof
* Replay UNWIND-EXIT-COST-2 and CI-INSTR-REBUILDS (merge commits eb9172d70, 194586919): the report lists the same
  caught/missed/timeout sets as TOOLING-EVAL's runs (`out/mutants/*/mutants.out`).
* Plants on the new command: a diff filter that drops a changed file, a survivors report that loses a MISSED line, a
  timeout not passed through.
* Cost: wall time per replayed story, and the measured mutants-per-diff distribution over the last 20 landed stories
  (`--list` only, seconds) to set the default shard.
