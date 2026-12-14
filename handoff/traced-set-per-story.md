# TRACED-SET-PER-STORY: each page_faults mode's traced set against a base, per story

Branch `task/traced-set-per-story`; decision D-X.276; plants `handoff/TRACED-SET-PER-STORY-plants.txt`.

## What is in force
- `xtask/src/tracedset.rs`, run by `so::run_so_only` after every product build (full or partial, any profile):
  each mode's key set from `target/product/<profile>/hot-text.signatures` + `libc-so/hot-text.signatures`
  (warm-up `<mode>.pre` left out). With `NIJI_TRACED_BASE=<dir>` (the base's two files, same layout, same
  profile) a key new to a mode is red unless `layout/traced-keys.d/<STORY-ID>.tsv` has `<mode> TAB <key> TAB <reason>`.
  Gone keys and new or vanished modes are reported only. Without the variable: `traced-set: NOT CHECKED`, pass
  (coordinator note #12321).
- `NIJI_TRACED_BASE` is no cache key input (`so_cache::key_env_names`): changing the base never misses the product
  or layout verdict cache.
- The train's release step is unchanged (it exports no NIJI_TRACED_BASE, so it prints NOT CHECKED).

## What the ops follow-up must deliver (the check is inert in story gates until then)
1. After a green train, keep per profile, beside `~/ci/layout-base/<profile>/layout-bins.tsv`, the files
   `target/product/<profile>/hot-text.signatures` and `target/product/<profile>/libc-so/hot-text.signatures`
   (the release ones from the `-rel` tree), as `~/ci/layout-base/<profile>/hot-text.signatures` and
   `~/ci/layout-base/<profile>/libc-so/hot-text.signatures` (only when newer than LAYOUT_GATE_MARK, as now).
2. Copy that directory to every role host (e.g. `~/ci/layout-base/` there) after each update.
3. Export `NIJI_TRACED_BASE=~/ci/layout-base/<profile>` in story gates (fast) and, if wanted, in the train's fast
   and release steps (that changes the release step: a separate decision). Same profile as the build, or the
   comparison is noise.
4. Optional: a stale base (older than the story's merge base) only over-reports keys next added since; acceptable,
   the red names them.

## Measured (keke, role n2, fast profile)
- Gate `traced-set-per-story-gate2` (direct tier, xtask bounded set, rc 0) with the hand-built base:
  `traced-set: 14 modes against <base>, 0 red, 10 ms` in the products step (dyn-true 49 keys, true 94). Added time
  about 10 ms. With the base set, a rebuild was a 2.0 s product-cache hit (the variable is no key input).
- Plants `traced-set-per-story-plants2`: 4 of 4 CAUGHT. tsps-dyn-true-key (traced build, memfrob added to the dynamic
  start-up trace) red with `TRACED-SET: mode dyn-true now runs memfrob`; the reason, mode and warm-up plants are
  caught by the unit tests. The base: this branch's own unplanted build (`traced-set-per-story-base`; the change is
  xtask-only, so libc's archive and trace equal the merge base's).

## Open
- The reason fragments accumulate (one per story that adds a start-up key); stale rows are harmless (a row only
  passes a key that is new against the base). A prune is cheap later if they grow.

## Next step
Land; then the ops story above. Do not redo: the base cannot come from the role (no .git, no lists in ~/wl/products;
building the base's lists costs a trace-at-build); a committed key record is forbidden by LT-5.
