# PRECHECK-REMOVED-AT-JOB-START: handoff

- Branch `task/precheck-removed-at-job-start`, head: see the hand-back (code f0230ca96 + line wrap 55dc3deca, record df3e220e4,
  this note on top).
- Role keke:~/w/r2. Jobs on keke on code head 55dc3deca: `precheck-removed-at-job-start-gate2` (gate,
  direct tier, `affected: ok`) and
  `precheck-removed-at-job-start-plants2` (plants: filter-removed, dir-any, split-space, file-any). The first pair
  (`-gate`, `-plants`, on f0230ca96) were green, 4 CAUGHT; superseded by the line wrap the health note asked for.

## What changed

`xtask/src/precheck.rs`: in a role without git, `stale_files` → `removed_entries` drops a missing merge-base entry
that the job's tested record names as already absent at the job's start. The record's line is `deleted=`, holding
tab-separated paths. A directory is dropped only when the line names every non-directory entry under it in the merge
base. A record without the line keeps the strict rule (unchanged behaviour). New helpers: `deleted_at_start` (parses
the record) and `absent_at_start`. Decision row D-X.266 (`records/decisions/D-X/D-X.266.toml`; the view is
train-owned, not regenerated).

## Decisions in force

- Ruling #11914 (coordinator, 12-12 20:37Z): the key is a precise list of DELETED files, made with
  `git diff --name-only --no-renames --diff-filter=D <merge base>`, written by the sync into `.synced` as `deleted=`.
  jobrun already copies `.synced` to `.tested/<label>`, so jobrun needs no change. Not `.changed`: it also names files
  the branch only modified, so a file modified before the job and deleted after it would go unseen, a false green.
- The brief's premise "jobrun keeps .changed in .tested/<label>" was wrong: jobrun copies only `.synced`.

## Open / next step

- **SYNC-DELETED-LINE (ops, its own story, an ops window):** sync_role.sh writes the `.synced` line
  `deleted=$(git -C "$wt" diff --name-only --no-renames --diff-filter=D "$mb" | paste -sd '\t')`.
  It must be written only when `--base` is given (`$mb` set). Until that lands, this change has no effect: every
  record lacks the line, so the strict rule applies.
- Not redone here: the paths of `ops handback-check` (content trees, git) are exact already.
