# IDS-ISSUED-ONCE (libniji side): `records new` takes only an id issued to its story

Branch `task/ids-issued-once-3`, cut from origin/next c43f65bf4 (coordinator note 06:40Z: start from next, not from the
old writer branch `task/ids-issued-once` 11b848465, which is superseded and must not land). The ops side is liella-ops
`task/ids-issued-once-4` @ 9618552 (unchanged by this leg); the coordinator merges it in an ops window, then this
branch lands through CI.

## In force

- `cargo xtask records new <kind> <id>` accepts `<id>` only when the role's `.issued` (`~/w/<role>/.issued`, lines
  `<id> <story>`, written by `ops reserve --story S <series>` on chisato) lists it for this story. Refused otherwise
  (never issued, another story's line, malformed line, no file, a file over 64 KiB) with the same text as liella-ops
  `reserve.how_to_issue` (kept equal by hand: `how_to_issue` in xtask/src/records/mod.rs; change both together).
- The placeholder ids (`D-NEW`, `COMPAT-NEW`, `SR-NEW`) still write `records/pending/<story>-<k>.toml` without a check
  (the service unreachable).
- Story: `--story`, else `NIJI_STORY` (not empty), else `task/<story>` upper-cased, with the branch from git, or in a
  synced role (no `.git`) from the `branch=` line of `.synced`. The brief said `LIELLA_STORY`; the old-name static check
  (D-X.114) refuses that name and nothing sets either, so it is `NIJI_STORY`.
- Exact story match, not the continuation chain: sync_role.sh clears `.issued` for a new owner, so the lines in a
  role always name its current story. The holder rule (chain may write) stays in CI and the hand-back check.
- Precheck hint, the xtask table in xtask/src/main.rs and CONTRIBUTING.md say: `ops reserve`, then
  `records new <kind> <id>`.

## Open / not done

- Brief step 3 (rules/developer-flow-reference.md) is liella-ops; the coordinator note says do not change liella-ops,
  and -4 already rewrote that section to this flow. Not touched.
- Flow gap (INFORMATIONAL): `records new` writes the skeleton in the role; the next sync (`rsync --delete`) removes it
  unless the agent copies it back to the worktree. The reference text could say so (liella-ops).

## Do not redo

- The `ops reserve` call from xtask (11b848465): build hosts have no ops CLI (#12752).

## Next step

Coordinator: merge liella-ops task/ids-issued-once-4, then land this branch.
