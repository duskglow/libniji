# PLANTS-COPY-INCREMENTAL handoff (leg 2, final)

Branch `task/plants-copy-incremental`; role shiki:~/w/sh5 (on /mnt/zram). Head: see `git log -1`.

## Decisions in force
- D-X.279 (plan/07-decisions/x-implementation-decisions.md; docs/plants.md "Incremental builds in a copy").
- Per command, not per job: cargo 1.99 probe on shiki (one-file crate) showed `CARGO_PROFILE_DEV_INCREMENTAL=true`
  does NOT beat `[build] incremental = false` (CARGO_BUILD_INCREMENTAL=false), and `CARGO_INCREMENTAL=1` makes
  `--release` incremental too. So `xtask/src/plants/incremental.rs::dev_only` admits only dev-profile cargo commands
  (and `cargo xtask so`), `env_for` sets `CARGO_INCREMENTAL=1` + `NIJI_PLANTS_INCREMENTAL=<pid>` on `sh -c` steps only,
  and `so::ProductBuild::command` removes `CARGO_INCREMENTAL` when the marker is set.
- Caller's own `CARGO_INCREMENTAL` (CI sets 0) and copies not in RAM: untouched (coordinator agreed, note on #12362).
- COORDINATOR NOTE (#12362): no second cap, no removal at job end; RAM stays in the warm copies' budget
  (`copies.rs::fit_budget`, D-X.246: the copy's size includes `target/*/incremental`, which `prune_to_cargo_cache`
  keeps as a cargo entry; LRU eviction of free copies). Leg 1 first built a slot cap + end cleanup; it is removed.
- Marker value is the process id so a plants test run inside a plants copy tells its own switch from an inherited one
  (leg 1's measure "after" run failed its baseline on exactly that; fixed, tests pass with the switch inherited).

## Measured (leg 2, job shiki:plants-copy-incremental-measure-2, code head cfd2dcf6c = the final code)
Same 4-plant file (handoff/PLANTS-COPY-INCREMENTAL-plants.txt), `--cold --copies 1`, copy in /dev/shm, one role.
"before" runs with `CARGO_INCREMENTAL=0` (what keke's `incremental = false` gives today); "after" with
`CARGO_BUILD_INCREMENTAL=false` (keke's config setting, which the per-command switch must beat).
- Seconds per no-product plant: before 55 55 59 60 (mean 57.3); after 11 12 11 11 (mean 11.3): **5.1x (-80%)**.
- Baseline build (first compile in the copy): 62 s before, 79 s after (+17 s writing the incremental data once).
- Job wall: 6:37 before, 2:09 after (3.1x).
- Disk writes of the job (`/usr/bin/time` File system outputs, ru_oublock; tmpfs writes do not count, so this is
  the NVMe proxy): before 76080 blocks, after 136 blocks: not risen.
- RAM: incremental data in the copy peaked at 806836181 bytes (769 MiB). /dev/shm used (whole host, other roles
  share it): before 3.33 -> 3.67 GB peak, after 3.16 -> 4.49 GB peak. The data stays in the copy's target/ and is
  counted and evicted by the warm copies' budget (no second cap, coordinator note #12362).
- keke itself not measured (no keke role); shiki stands in for the per-plant factor.
- Leg 1's measure (head aa4f67228, cap version) is SUPERSEDED (its after-run baseline failed on the marker bug).

## Jobs on the final code (leg 2)
- shiki:plants-copy-incremental-plants-2 and shiki:plants-copy-incremental-gate-2 (affected --run) on head 3272c64d2: 4 of 4 CAUGHT (warm copy, 13 s baseline and per plant), gate 11 of 11 suites ok.
- After the gate: b2f172085 moves the D-X.279 row into records/decisions/D-X/D-X.279.toml and restores the
  generated view (no code; handback-check static + clippy ok on it).
- SUPERSEDED: shiki:plants-copy-incremental-plants (4 of 4 CAUGHT, warm copy, 14 s per plant; older head),
  shiki:plants-copy-incremental-gate (rc 1: audit_modules_are_leaves, so.rs used `plants::`; fixed in 3272c64d2 by
  moving the two env names into so.rs so plants stays a leaf).

## Next step
None in this story: hand back. Only follow-up: after landing, the dispatcher verifies keke's plant times.

## Open
- Informational: keke itself not measured (no keke role); the dispatcher verifies there after landing (coordinator).
