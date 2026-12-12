# PRODUCT-CACHE-ATTRIBUTION: the product cache stores in agent gates

Branch `task/product-cache-attribution-2` (it continues `task/product-cache-attribution`; roles mei:~/w/s1, then
keke:~/w/n4 for run 2). Code head: `3bfbc64fa` (only handoff notes are on top of it).
State: COMPLETE. Gate green, the 6 plants caught, a store and a hit in agent gates. Run 2 changed no code: it
answered the coordinator's two conditions of #11853 (below) and sorted the jobs.

Jobs that prove the final code (head `3bfbc64fa`): mei `product-cache-attribution-gate-e`,
mei `product-cache-attribution-plants-e`, both rc 0.

## What changed (and why not the brief's mechanism)

* The brief's "keep events whose pid is in the build's cgroup" cannot work. An unprivileged fanotify listener is told
  pid 0 for every open but its own (probe on mei, 6.8.0), and mount or filesystem marks inside a user namespace are
  refused (EPERM). Challenge #11853 was accepted by the coordinator with conditions (below).
* `tools/so_view.py` (new): runs a command in a new unprivileged user and mount namespace (same uid and gid, no
  capability after exec). There the tree is a read-only overlay of itself (lower layers: the tree and an empty
  tmpfs, detached once mounted), with the real `target/` bound back. A command named by path is opened BEFORE the view
  is made and executed through that descriptor, because inside the new user namespace another process's
  `/proc/<pid>/exe` is refused (EACCES; this was gate-b's failure). The view is refused, and the command runs
  unchanged, on: no user namespace or overlay; another mount of the same file system that shows the tree; a mount
  inside the tree (other than target/); `:`, `,` or `\` in the path.
* `cargo xtask affected --run`: when the products step runs beside other steps, it runs as
  `python3 -I tools/so_view.py <root> -- /proc/<xtask pid>/exe so`. Run alone, it is unchanged.
* `tools/so_reads.py`: syncs on its own open of a regular file of the tree, on a `sync <name>` stdin line (the old
  sync file in target/ is gone: a FID group with an overlay mark cannot also mark another file system, EXDEV).
* `xtask/src/so_cache.rs`: the `Reads` protocol, `VIEW_SCRIPT`/`VIEW_ENV`, the log line `so: product cache: read
  watcher on this build's own view of the tree (its processes only)`, and the test
  `a_build_in_its_own_view_sees_its_children_and_not_a_test_beside_it`. Its child prints its markers on lines of
  their own (the harness writes `test <name> ... ` with no newline first; matched by line start, the parent had
  waited for ever: the hang in unit2, unit3 and gate-c, which a previous note misread as a pass).
* D-X.191 is extended (in its record, records/decisions/D-X/D-X.191.toml; the generated view is unchanged). The key, the sha256 check and the store rule are unchanged.

## Evidence (mei, role s1)

* gate-c (head fcfd9108b, the products step beside the clippy/test steps): `so: product cache: read watcher on this
  build's own view of the tree (its processes only)`, `so: trace cache stored b7413f0f…`, `so: product cache stored
  29b8e55e… (1693 products)`, `step: so/total 357.3s`. (Its only red: the view test hang, fixed in 25787e104.)
* gate-d (head 25787e104, a test-only change on top of gate-c): `so: product cache hit 29b8e55e…`,
  `step: so/total 1.9s`; summary 389 s, 10 suites ok, 971 passed, 0 failed. The view test `... ok` (it asserts
  `view true write Err(Some(30))`, i.e. EROFS on a write outside target/).
* gate-e (head 3bfbc64fa, final code: run.rs refactor and line wraps change the xtask binary, so a new key): `read watcher on this build's own view`, `trace cache stored 48d31485…`, `product cache stored ff626f72… (1693 products)`, `step: so/total 179.7s`; 10 suites ok, 971 passed; the view test ok.
* plants-d and plants-e (final code): 6 of 6 caught (`handoff/PRODUCT-CACHE-ATTRIBUTION-plants.txt`).
* Condition (a), watched locations before and after, nothing lost. Before (next): every directory of the tree but
  target, fuzz/target, .git and `__pycache__`, plus `target/so-cache/reads/sync`. After: the same tree directories
  (`outside()` and the walk are unchanged; inside a view they are the view's inodes); a products step run alone is
  unchanged (real inodes). The sync dir is gone: its events were only ever sync markers, never written as reads or
  put in the key; the marker is now the watcher's own open of a tree file. Nothing outside the tree either way.
  Measured (run 2, keke role n4, the real tree): the directories the watcher marks, by `outside()` of each version
  and its walk, outside the view (next's so_reads.py) and inside it (the branch's, root an `overlay`): 610 and 610,
  the lists identical.
* Condition (b), a build that writes outside target/ fails loudly in a real gate. Diagnostic gate
  `product-cache-attribution-2-erofs-demo` (keke, role n4; `cargo xtask affected --run`, Direct tier; a scratch
  commit, never pushed, made `crates/boundary/build.rs` write `build-wrote-here` beside its sources). The products
  step, beside the boundary tests in its view, printed `read watcher on this build's own view of the tree` and then
  `failed to run custom build command for niji-boundary ... build script write beside its sources: Os { code: 30,
  kind: ReadOnlyFilesystem, message: "Read-only file system" }`; the gate log shows `302.8s FAIL products (cargo
  xtask so)`. The same build script, run by the tests' build outside the view, did write the file (the role was
  synced back clean). The job was then stopped (rc 143): the rest of it was not evidence. The detailed log is a copy
  of the role's `target/affected.log` in the job's work directory on keke (`erofs-demo-affected.log`).

## CI-INSTR (#11845): not the same cause

`cargo xtask bench` runs `so` in-process with nothing beside it. Of 60 runs: 30 stored, 22 not stored, 8 hits or
other. The product store failed on 346-351 files, all `crates/*/tests/**/*.rs`, opened after the trace store. No
overlapping job separates stored runs from failures; the opener is not identified. Recommendation (next story): run
bench's build (bench.rs `run_so_as`) under `so_view.py` as a child, and keep each run's reads file. CI-INSTR hit rate
after landing: owed.

## Superseded jobs (do not cite)

gate, plants (killed after 17 s), unit, unit2, unit3 (view test hung), gate-b (products: /proc/<pid>/exe refused),
plants-b (killed, stale code), plants-c (baseline hang), gate-c (rc 1: the view test hang, fixed in 25787e104; its
store evidence above stands), gate-d and plants-d (green, on 25787e104; the code moved in 3bfbc64fa, so gate-e and
plants-e replace them), product-cache-attribution-2-erofs-demo on keke (diagnostic, red by design: condition (b)).

## Next step

None for this story. Land; then measure the CI-INSTR hit rate and take the recommendation above as its own story.
