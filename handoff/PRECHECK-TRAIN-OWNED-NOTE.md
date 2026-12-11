# PRECHECK-TRAIN-OWNED-NOTE

Branch `task/precheck-train-owned-note`, code head c94a5cb95 (this note is a prose commit on top of it).

## Done
- `xtask/src/precheck.rs` `train_owned_verdict`: a changed train-owned view is now a NOTE, not red (the dispatcher
  restores it at hand-back). There is one note per view, naming the file, the exact `git checkout <merge-base> -- <file>`
  command and what to edit instead.
- The merge base comes from `Changes.merge_base`, which is new: `from_git` sets it from `git merge-base`, and a role
  sets it from `.synced` `merge_base`. When it is unknown the note gives the `$(git merge-base HEAD origin/next)` expression.
- `train_owned_source(views_toml, file)` gives what to edit instead:
  - decision, compat or saturation views: `records/<dir>/`, the view name, its series and `cargo xtask records new <kind> <id>`
  - views with a `dir` (differences, the saturation index): that directory
  - every view: its head and tail prose files
  - KERNELS.md: the fast* kernel doc comments
  - symbols.tsv: the code and spec it maps
- Test `train_owned_view_change_is_a_note_with_the_restore_command`:
  - a changed view gets the note and the command
  - a view the branch restored gets nothing
  - a branch that changes no view gets Ok
  - with no merge base known, the note uses the fallback expression

## Proof
Gate `precheck-train-owned-note-gate` on kanon (kn1) passed: rc 0, `affected: ok`, 841 xtask tests passed. This is
the Xtask bounded set; FULL is the train's.

## Not done / open
- No plants: the brief names only the gate.
- CI's `ci.train_owned_changes` (ops) is not touched. It is still red on the train, as the ops side of TRAIN-OWNED-AUTOFIX intends.

## Next step
None. The change is ready to land.
