# XTASK-UNKNOWN-CMD-FAILS: an unknown xtask command fails

Branch `task/xtask-unknown-cmd-fails`; the head is in the hand-back.

## Decisions in force

- No command, or one with no dispatch arm: the usage on stderr, exit 2 (before the tree is looked for).
  `help`, `--help`, `-h`: the usage on stdout, exit 0. The `_` arm of the dispatch is now unreachable and returns
  an error, never success.
- One source: `xtask/build.rs` writes `COMMANDS` (`$OUT_DIR/xtask_commands.rs`) from the string patterns of the arms
  of `main.rs`'s `let result = match cmd {` block (arms 8 spaces in, until `    };`). An arm in another form panics
  the build, so a command is never silently left out. `crate::is_command(c)` checks the first word.
- Checked against it: `affected`'s XTASK_AUDITS, XTASK_TRAIN (commands; its precheck names against CHEAP_STEPS),
  XTASK_ASM_STEPS, LAYOUT_CHECK and each literal `xtask_cmds.insert` in affected's sources (unit test
  `gate_commands_are_dispatched_commands`); every `cargo xtask <c>` in a plants line (rejected when the file is read).
- Precheck's steps run in process (`cheap_step`, whose `_` arm already errors); GEN_PRECHECKS was already tested
  against CHEAP_STEPS. Commands found at run time (example steps from `t.time(` lines) are covered by the failing
  catch-all: an unknown one is now a red step.

## Open questions

None. `fork-locks` is no longer in XTASK_AUDITS on this base (removed before this story); no table named a missing
command when the test was added.

## Exact next step

None if the gate and plants are green.
