# SELECT-CORE-SUPPORT-HELPER handoff

Branch `task/select-core-support-helper`, code commit 4b6e7bf89 (on next ff1a0bf92). Decision D-X.210. Closes spin-up
backlog #68 (owed since 11-20, #6930).

## Premise (challenged, #9953, accepted by the coordinator)

The brief said a change to any `crates/core/tests/support/` helper selects all ~147 core targets. On next ff1a0bf92 that
was already fixed by AFFECTED-SELECTION-FOLLOWUPS: selection follows `Target::uses` (`#[path]`, `mod`, `include!`).
Before this change, `affected --list --files <f>` gave these core targets per file (of 154): timeout 45, contain 73,
oracle 65, skip_note 82, scratch 33, kernel 3, corpus 2, dns_server 2, single_thread 2, sync_trap 1,
helpers/exec_stage 3. Two files were left: `support/verdict.rs` and `support/verdict_programs.rs` selected all 154,
though no core target compiles either. Only niji-math tests include `verdict.rs` by path. "No target compiles it" was
being treated as "cannot be told". The coordinator ruled: do only this narrow residual.

## Change

`support_users` (xtask/src/affected.rs): a Rust file that is in the tree (new `Repo::support_rust`, every Rust file of
the support directories some target names) and that no target compiles selects only the targets whose `uses` cannot be
told. Today that is none. A file not in the tree (deleted or renamed) keeps the whole-directory rule, because a target
may still include it by its old path. `uses` is read from the tree when selection runs, so a new user is picked up the
day it is added.

## Proof

- Test `direct_tier_selects_no_core_target_for_a_support_file_none_compiles`. It checks: verdict*.rs select only the
  core targets that cannot be told (none); niji-math's users are still selected; a new target that `#[path]`-includes
  verdict.rs (its `uses` built by `support_edges` over the real file list) is selected, and only the users are; a
  deleted file selects the whole directory.
- Plants (handoff/SELECT-CORE-SUPPORT-HELPER-plants.txt): 4 of 4 CAUGHT, job `select-core-support-helper-plants`.
- Gate: `select-core-support-helper-gate` rc 0.

## Replays (job `select-core-support-helper-replays`, direct tier, next ff1a0bf92 vs branch)

No merge into next since 10-25 had test-side changes only in core `support/`. So the replays are the two merges that
touched verdict*.rs, plus one control, each run two ways: the full changed-file list, and the support-only subset.

| merge | list | before (targets / core) | after |
|---|---|---|---|
| dc80e4676 math-oracle-profile | full (12 files) | 164 / 154 | 10 / 0 |
| dc80e4676 | support only | 164 / 154 | 10 / 0 |
| dc3c1a6b6 tva-math-verdict-cache-2 | full (22) | FULL (xtask changed) | FULL |
| dc3c1a6b6 | support only | 164 / 154 | 10 / 0 |
| 0d94f3bdd compat19-allowlist (control, contain.rs) | full (23) | core 75 | core 75 |
| 0d94f3bdd | support only | 82 / 73 | 82 / 73 |

Gate minutes this saves, estimated (not measured on a replayed gate): the `test -p niji` step it removes took 287 s and
388 s in two recent gates that selected about 150 core targets (localedef-inputs-gate2, headers-stage2-gaps-m-gate).
So about 5 to 6.5 min per gate that touches only verdict*.rs. Two such merges since 10-25, so the effect on the trend
is small. The gate-trend growth comes from elsewhere.

## Next step

None for this story. Don't redo the per-file survey; the numbers above are from `affected --list --files` on ff1a0bf92.
