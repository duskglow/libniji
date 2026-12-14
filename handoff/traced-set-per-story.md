# TRACED-SET-PER-STORY: each page_faults mode's traced set against the merge base build's, per story

Branch `task/traced-set-per-story-2` (run 2; run 1 was `task/traced-set-per-story`); decision D-X.276; plants
`handoff/TRACED-SET-PER-STORY-2-plants.txt`. Run 2 fixed review CR-TRACED-SET-PER-STORY-R1's two blocking findings.

## What is in force
- `xtask/src/tracedset.rs`, run by `so::run_so_only` after every product build. `build_so_only` returns `Made`:
  `Full` (built or product-cache restore), `Partial { ld }`, `Imported`. Only this run's lists are judged: an
  import prints NOT CHECKED; a partial build without `ld` leaves the `dyn-` modes out (libc-so/ is the full build's).
- Product cache (`so_cache::side_files`): the profile's `libc-so/` lists are side files now, and a restore (hit or
  PLANTS-ONE-BASELINE snapshot) removes every side file the entry lacks before copying: the side files are the
  entry's exactly (review blocking 1).
- Identity (review blocking 2): every `Full` build writes `target/product/<profile>/traced-set.id` = the manifest's
  `head <commit>` and `profile <profile> <layout>` (not a side file: written after every build, a hit included).
  The base is `$NIJI_TRACED_BASE/<profile>/<merge base>/{traced-set.id, hot-text.signatures, libc-so/hot-text.signatures}` (D-X.280).
  Merge base: the role's `.synced` `merge_base`, else `git merge-base HEAD origin/next`. An id naming another
  commit or profile (or none): red `base refused`. No variable / no merge base / no `<merge base>/` dir: NOT
  CHECKED, pass. Every line carries `[base <commit12> <profile>]`.
- `NIJI_TRACED_BASE` stays out of the cache keys.

## What the ops follow-up (#629) must deliver
1. After a green train, per profile (fast from the role tree, release from its `-rel` tree), when
   `target/product/<p>/traced-set.id` is newer than LAYOUT_GATE_MARK: read its `head` (= the train's synced tip, the
   commit next becomes) and copy `traced-set.id`, `hot-text.signatures`, `libc-so/hot-text.signatures` into
   `~/ci/traced-base/<p>/<head>/` (temp dir + rename). Keep the newest ~30 heads per profile (a story's merge base
   is a recent next head); about 120 KB each (fast, measured).
2. Copy `~/ci/traced-base/` to each role host after each update.
3. Story gates: `export NIJI_TRACED_BASE=~/ci/traced-base` (the root; each build reads its own `<profile>/`
   directory, D-X.280), so one export serves the fast and the release step of a job.
   The train's release step stays unchanged unless decided separately.
- The check picks the merge base's dir by itself, so a store holding newer heads never reds a story on a key a
  later story removed (the review's "base newer than the merge base" case).

## Measured (run 2; shiki, role sh4, fast profile)
- `traced-set-per-story-2-base`: full build (cache miss, 360 s), `NOT CHECKED: no base`, check 3 ms; it wrote
  `traced-set.id` (head = the synced head) and stored a cache entry including `libc-so/`.
- `traced-set-per-story-2-hit`: same tree with the base: product-cache hit (2.7 s) and the restored `libc-so/` gave
  dyn-true 49 / dyn-tool 191 keys. 14 modes against the base, 0 red, 5 ms.
- Gate `traced-set-per-story-2-gate2` (direct tier, xtask bounded set) rc 0; plants `traced-set-per-story-2-plants2`
  9 of 9 CAUGHT. The plant base is `~/work/TRACED-SET-PER-STORY-2/base/<merge base>/`, built from this branch's
  unplanted build with the id's head set to the merge base by hand (xtask-only change).

## Open
- RULING NEEDED (in the hand-back): host independence of the traced set is not established. The base is built on
  the train host and compared on role hosts; start-up code may take CPU-dependent paths (boundary/src/dispatch.rs
  picks kernels at start-up). Recommendation: the ops story compares one role build with the train's base for the
  same head once (expect 0 new keys) before enabling; if it differs, add the host's CPU class to the id and store.
- Not done (review notes, non-blocking): ld.so's own trace (`ldso-text.signatures`) is not compared; reason
  fragments never expire and are not parsed by `cargo xtask static`; NIJI_TRACED_BASE is a third base variable
  beside NIJI_LAYOUT_BASE_BINS/_DATA (unify when ops delivers both from one store).

## Next step
Land; then ops #629 as above. Do not redo: the base cannot come from the role (no .git, building the base's lists costs
a trace-at-build); a committed key record is forbidden by LT-5.
