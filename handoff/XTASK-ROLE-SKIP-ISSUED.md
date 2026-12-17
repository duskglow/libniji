# XTASK-ROLE-SKIP-ISSUED

Branch `task/xtask-role-skip-issued` (from origin/next f4e137897).

## What changed
- `tools/role-local-files`: the one list of role-local names (target, .git, .synced, .released, .issued, .changed,
  .changed.hdr, .changed.xtask, .changed.abi). One name per line, `#` comment lines.
- `xtask/src/precheck.rs`: `role_skip` reads that file (compiled in with `include_str!`, so cargo rebuilds xtask
  when the file changes; no runtime read that can fail) instead of a hard-coded `matches!`; `.issued` is now skipped.
- Tests: `the_sync_files_are_not_role_content` names `.issued` (and `.issued.new`, `src/.issued` stay content);
  new `a_sync_rewriting_only_role_local_files_leaves_no_stale_files` (every listed name newer than the job: no
  stale files; a newer source file still counts).
- Plants: `handoff/XTASK-ROLE-SKIP-ISSUED-plants.txt` (drop `.issued` from the file; bypass the list in role_skip).

## Decision
Picked the shared file over a pinned-list test: both earlier drifts (.changed.abi, .issued) were names added on the
ops side, which a pinned list in this repo cannot see. With one file both readers use, drift is impossible by
construction once the ops side reads it.

## Ops side (not in this repo; needs an ops change)
`liella-ops tools/sync_role.sh` holds three copies of the list (rsync `--exclude=/...`, the tar-path `find ! -name`,
and `content_tree`'s `git rm --cached`). Each should be built from `$wt/tools/role-local-files` (strip `#` and blank
lines), falling back to the current built-in list when the worktree predates the file.

## Next step
None in this repo once the gate and plants are green; route the ops change above.
