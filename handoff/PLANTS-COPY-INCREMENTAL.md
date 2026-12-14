# PLANTS-COPY-INCREMENTAL handoff (leg 1 -> leg 2)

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

## Measured (leg 1, job plants-copy-incremental-measure, shiki, head aa4f67228 = the earlier cap version)
Same plants file (handoff/PLANTS-COPY-INCREMENTAL-plants.txt then 7 plants), `--cold --copies 1`, /dev/shm.
- before (`CARGO_INCREMENTAL=0`, = keke today): per plant 55 55 60 56 83 61 64 s; wall 10:22; FS outputs 128232
  blocks; peak /dev/shm used 2.92 GB.
- after (`CARGO_BUILD_INCREMENTAL=false`, keke's setting): baseline FAILED (test bug above), so no per-plant numbers;
  incremental peak 925 MiB in the copy; FS outputs 88 blocks. SUPERSEDED.

## Exact next step (leg 2, ~25 calls)
1. ALREADY STARTED by leg 1 at cfd2dcf6c (01:40Z): jobrun `plants-copy-incremental-measure-2` (`measure.sh 2`); just `~/bin/jobwait` it
   (kind counts; script already on shiki; it uses the current plants file, now 4 plants). Report the per-plant
   factor before/after, FS outputs (NVMe proxy, ru_oublock) and peak /dev/shm.
2. Plants: `jobrun plants-copy-incremental-plants plants -- sh -c '. ~/.cargo/env; cd ~/w/sh5 && cargo xtask plants
   handoff/PLANTS-COPY-INCREMENTAL-plants.txt --dir /mnt/zram/claude/PLANTS-COPY-INCREMENTAL/plants-2 --timeout 600'`.
3. Gate: `jobrun plants-copy-incremental-gate gate` (affected --run). Then report json, precheck, handback-check.

## Open
- Informational: keke itself not measured (no keke role); the dispatcher verifies there after landing (coordinator).
