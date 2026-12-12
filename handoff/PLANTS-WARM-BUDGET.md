# PLANTS-WARM-BUDGET: warm plants copies within a per-host size budget

Branch `task/plants-warm-budget`; the change is commit `cef19932c` (the head adds only this note and the report).

## What it does (D-X.246, docs/plants.md "Warm copies")

- Pool: every role's warm copies on the file system, `<warm>/../*/copy-<n>`; a copy counts only when its
  `copy-<n>.lock` exists beside it, so `--warm <dir>` never touches unrelated directories.
- Budget: the GiB in `<warm>/../budget-gib` (the operator's setting: a regular file, read up to 64 bytes, a finite
  number from 0 to 1e6; anything else is ignored, and the line says why), else 1/3 of the file system (`stat -f`).
- `take_warm` sets the lock file's mtime (the copy's last use). `fit_budget` runs after the take and before the
  sync. The own copy counts at max(its size, the largest copy's); the others at their allocated size (lstat walk;
  hard links counted once). Over the budget the others go LRU-first, each under its own non-blocking `flock`, and
  their lock files stay. If that is still not enough, the run's own copy is removed (the run holds it) and the run
  copies cold, with one line.

## Decisions in force

- Share 1/3: leaves 2/3 for cold copies, builds and tests. Shiki's 63 GB gives 21 GB (2-3 copies); mei's /mnt/zram
  gives 45 GB.
- The own copy is removed when it does not fit, so an idle warm copy does not sit beside the cold one. This goes
  beyond the brief's "goes cold".

## Measured (mei)

- Gate `plants-warm-budget-gate`: 10 suites, 920 passed, 0 failed (direct tier).
- Plants `plants-warm-budget-plants`: 8 of 8 CAUGHT. The job ran warm in both copies under the new code (pool under
  budget: no eviction), 125 s wall.
- Sizing cost, using du as a proxy for the same lstat walk: 369 ms for 17 GB / 117,614 entries on /mnt/zram, 89 ms
  for 30,190 entries on /dev/shm. This is paid once per copy taken. No paired before/after plants wall time was run.

## Open

- Concurrent takes count each other's still-growing copy at its current size, so the pool can briefly overshoot by
  that growth (noted in D-X.246).
- Hosts with a known tight disk (shiki) may want an explicit `budget-gib`. The operator decides.

## Next step

None. It lands as is.
