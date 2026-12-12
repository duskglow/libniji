# PRODUCT-CACHE-ATTRIBUTION: the product cache stores in agent gates

Branch `task/product-cache-attribution` (role mei:~/w/s1). Code head: `d666c0ae1` (this note is on top of it).

## What changed (and why not the brief's mechanism)

* The brief's "keep events whose pid is in the build's cgroup" cannot work. An unprivileged fanotify listener is told
  pid 0 for every open but its own (probe on mei, 6.8.0: the listener's pid shown; a child `cat` and a grandchild
  under sh both 0), and mount or filesystem marks inside a user namespace are refused (EPERM). Challenge #11853 was
  accepted by the coordinator with conditions (below).
* `tools/so_view.py` (new): runs a command in a new unprivileged user and mount namespace (same uid and gid, no
  capability after exec), in which the tree is a read-only overlay of itself (lower layers: the tree and an empty
  tmpfs, detached once mounted), with the real `target/` bound back. A `target` symlink (keke) is left alone. It
  refuses the view, and the command runs unchanged, on: no user namespace or overlay; another mount of the same file
  system that shows the tree; a mount inside the tree (other than target/); `:`, `,` or `\` in the path.
* `cargo xtask affected --run`: when the products step runs beside other steps, it runs as
  `python3 -I tools/so_view.py <root> -- /proc/<xtask pid>/exe so`. Run alone, it is unchanged.
* `tools/so_reads.py`: it syncs on its own open of a regular file of the tree, the one pid it is told, on a
  `sync <name>` stdin line. The old sync file in target/ is gone, because a FID group with an overlay mark cannot
  also mark another file system (EXDEV). Overlay handles are taken with AT_HANDLE_FID. Each directory is marked
  before it is listed (the original order).
* `xtask/src/so_cache.rs`: the `Reads` protocol, the `VIEW_SCRIPT`/`VIEW_ENV` constants, and a log line
  `so: product cache: read watcher on this build's own view of the tree (its processes only)` (or `on the tree
  (every process)`). New test `a_build_in_its_own_view_sees_its_children_and_not_a_test_beside_it` (it extends the
  watcher tests in the same module): a grandchild's out-of-key open is seen and stops the store; the test process's
  open is not seen; a write outside target/ fails with EROFS (os error 30); the mount refusals.
* D-X.191 is extended (plan/07-decisions/x-implementation-decisions.md). The key, the sha256 check and the store rule
  are unchanged.

Pitfalls found (do not redo): a single lower layer is EINVAL; a second lower layer inside the tree is ELOOP;
removing the empty lower-layer directory after mounting makes the overlay root list nothing; a bind source fd must
be opened after unshare.

## Coordinator conditions (#11853), to show in the hand-back

* Watched before: every directory of the tree except target, fuzz/target, .git and `__pycache__`, plus the sync dir
  `target/so-cache/reads/sync`. After: the same tree directories (the view's inodes inside a view, the real ones
  otherwise); no sync dir. Nothing outside the tree was watched before or after.
* EROFS in the gate: the new unit test runs in the gate's xtask tests. Quote its `ok` line from the gate log.

## Jobs

* Running at this note: **mei:product-cache-attribution-gate-b** and **mei:product-cache-attribution-plants-b** (5
  plants, `handoff/PRODUCT-CACHE-ATTRIBUTION-plants.txt`, dir /mnt/zram/claude/PRODUCT-CACHE-ATTRIBUTION/plants-2).
* SUPERSEDED: product-cache-attribution-gate and -plants (killed after 17 s: started after a sync that returned rc 4
  BUSY, on the old tree); -unit and -unit2 (earlier WIP: the child's test name was wrong, then the hang caused by the
  removed empty layer); -unit3 passed (17 so_cache tests) on the code now at head.

## Next steps (exact)

1. `ssh mei '~/bin/jobwait product-cache-attribution-gate-b product-cache-attribution-plants-b'`; fix any red.
2. In the gate log (`~/logs/product-cache-attribution-gate-b.log`, role `target/affected.log`), find
   `read watcher on this build's own view` and `product cache stored` (and `trace cache stored`), plus `so/total`.
   If it says `not stored`, the list names the reader.
3. Measurement (brief step 4): make a test-only commit, sync, run `product-cache-attribution-gate2`, and expect
   `product cache restored` with a small `so/total`. Before this change no gate stored (GATE-HALF-BUILD-REUSE: hit
   2.5 s against 173.3 s warm and 245.6 s cold on mei). Then restore the tree (the gate's record is by tree hash).
4. CI-INSTR (#11845), step 2: **not the same cause**. `cargo xtask bench` runs `so` in-process with nothing beside it.
   Of 60 runs: 30 stored, 22 not stored, 8 hits or other. The trace cache stored in all of them; the product store
   failed on 346-351 files, all `crates/*/tests/**/*.rs` (350 of the tree's 353), opened after the trace store
   (before `libc-archive`). No overlapping job kind separates the stored runs from the failures, and no ops process
   uses ~/w/ci-instr. The opener is not identified; the pattern is a compile of every test target. Recommend
   (RULING/next story): run bench's build (bench.rs `run_so_as`) under `so_view.py` as a child
   (`/proc/self/exe so`, `NIJI_FULL_PROFILE=1`). If the reads are external, that fixes it; if they persist inside the
   view, the build itself opens them. Also keep each run's reads file. CI-INSTR hit rate after landing: owed.
5. Report `handoff/reports/PRODUCT-CACHE-ATTRIBUTION.json`, `ops handback-check`, hand-back (JOBS: gate-b, plants-b).
