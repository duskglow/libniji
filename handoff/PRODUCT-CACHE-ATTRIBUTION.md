# PRODUCT-CACHE-ATTRIBUTION: the product cache stores in agent gates

Branch `task/product-cache-attribution-4` (it continues `-3`, `-2` and `task/product-cache-attribution`; roles
mei:~/w/s1, keke:~/w/n4 for run 2, shiki:~/w/sh4 for run 3, shiki:~/w/sh3 for run 4). Code head: `be666afd6`, a merge of origin/next (only
handoff notes are on top of it). State: see "Run 4" (review CR-PRODUCT-CACHE-ATTRIBUTION-3-R2, its
two blocking findings, as the coordinator ruled at the cap).

## Run 4: SIGKILL passes through; the view test skips on a missing capability (review R2, blocking 1 and 2)

* Blocking 1 (`7f60d76c7`, tools/so_view.py `wait_for`): signal.signal(SIGKILL or SIGSTOP, SIG_DFL) raised EINVAL,
  so a SIGKILLed build ended so_view.py with a traceback and status 1. The call is now skipped for those two (their
  action cannot be changed and is already SIG_DFL). The view test checks `kill -KILL $$` ends the step by signal 9,
  beside the SIGTERM case.
* Blocking 2 (same commit, the view test): the first run (an overlay type that does not exist) now asserts on every
  host only what holds on every host: a `so-view: none` line, the build in the test's own namespaces (`ns own`), its
  write in the real tree, its watcher seeing the read beside it. Then it classifies the reason: `unshare: ` (any
  error), or EPERM on `/proc/self/{setgroups,uid_map,gid_map}`, `mount --make-rprivate /` or `mount tmpfs` means no
  capability, and the test skips printing the reason. Otherwise it must be `mount overlay: ` (the namespace was made).
  The second run's skip list is the same plus `mount overlay: ` (unchanged review note: any overlay error skips there).
* Shown skipping on shiki (the test binary run directly, outside cargo): under `unshare -r` with
  `user.max_user_namespaces=0` written in that namespace (the child's unshare gets ENOSPC):
  `skipped: ... so-view: none (unshare: No space left on device)`; under a seccomp filter returning EPERM for mount(2)
  (a namespace with no capability, what a restriction of unprivileged user namespaces leaves; a scratch C tool in
  the job work directory, not in the tree): `skipped: ... so-view: none (mount
  --make-rprivate /: Operation not permitted)`. Both `... ok`, after the fallback checks passed. The sysctl
  `kernel.apparmor_restrict_unprivileged_userns` itself is 0 on shiki and needs root to set: not tried.
* Plants (`handoff/PRODUCT-CACHE-ATTRIBUTION-4-plants.txt`, job `product-cache-attribution-4-plants2`): 7 of 7 caught:
  the two new ones (the SIGKILL call put back; a make-rprivate EINVAL, which must fail the test, not skip it) and
  run 3's five again, since the test that catches them changed.
* Not done (review notes, not blocking, still open): `mount overlay: ` in the second run's skip list also skips on
  an EINVAL from a regressed option string; the build stays in so_view.py's process group, so a terminal Ctrl-C
  reaches it twice. And run 3's list below.
* Merged origin/next (`be666afd6`, as the next-keeper asked): next moved the products step into
  `products_step(cargo, overlap)`, which sets `ProductsUse::Writes`. It now takes `root` and builds its command with
  `products_command` (so_view.py beside other steps), keeping `ProductsUse::Writes`; its test caller passes `root()`.
  If GATE-CI-OVERLAP-2 lands first, `products_command` should use its `own_image()` (not checked: not on next yet).

Jobs of run 4 (head `be666afd6`, shiki role sh3, affected base origin/next): `product-cache-attribution-4-gate2`
(Direct tier, 10 suites ok, 979 passed, 0 failed; the products step beside the tests printed `read watcher on this
build's own view of the tree`, `trace cache stored 6f4854bc…`, `product cache stored d92749d5… (1693 products)`,
`step: so/total 597.2s`, one cold run, no comparison claimed; the view test ok) and
`product-cache-attribution-4-plants2` (7 of 7 caught), both rc 0. Precheck GREEN on the merged head. Superseded:
`product-cache-attribution-4-plants` (7 of 7, rc 0, on 61e370e88 before the merge), `product-cache-attribution-4-gate`
(stopped for the merge the next-keeper asked for). Step 0 ran late: clippy and static ran in precheck on 61e370e88
(the fixes and plants file on the inherited head), GREEN, not on the inherited head alone.

## Run 3: no view means no namespace (review R1, blocking 1)

* The finding: after `unshare()` succeeded, a later failure (no overlay in a user namespace, a mount refused) left the
  build in the new user and mount namespace, while the docstrings and D-X.191 said it ran unchanged.
* Fix (`b63f0b456`): a forked child makes the view and execs the build in it; `so_view.py` itself never unshares. It
  waits, passes SIGINT/SIGTERM/SIGHUP/SIGQUIT on, and ends with the build's status or the same signal. The child sets
  PR_SET_PDEATHSIG=SIGKILL (after the unshare, which clears it), so the build dies with so_view.py. On a refusal
  (checked before any fork) or any failure in the child, the child writes the reason on a close-on-exec pipe and
  ends; so_view.py prints `so-view: none (<why>)` and execs the build itself, in its own namespaces and the real tree.
  This differs from the coordinator's wording ("probe in a forked child, then re-exec without namespaces on a late
  failure"): no exec can leave a user namespace, so the process that makes the view must not be the one that runs
  the fallback. With the view made in the child, nothing has to be undone and no second probe is needed.
* Test (extended, `a_build_in_its_own_view_sees_its_children_and_not_a_test_beside_it`): a run with a so_view.py
  whose `OVERLAY` file system type does not exist (the mount fails with ENODEV inside the new namespace) prints
  `so-view: none (mount overlay: ...`, the build side reports the test's own user and mount namespace (`ns own`),
  its write lands in the real tree, and its watcher sees the read beside it, so the store stops. The view run also checks
  `exit 7` and `kill -TERM $$` come back through so_view.py, and the test now skips only on a missing capability
  (`unshare`, the id maps, the overlay mount); any other reason for no view fails it (review note on the skip).
* Probe on shiki (6.8.0): in the view the command's user ns differs; SIGTERM to so_view.py reached the command
  (rc 3 from its trap); SIGKILL of so_view.py killed its `sleep` child; with the overlay type failing, the command
  ran in the original user ns (uid_map `0 0 4294967295`) without NIJI_SO_VIEW, rc 5 passed through.
* D-X.191 and both docstrings now describe exactly this.
* Not done (review notes, not blocking, open): view not wired into bench/counts/percall/plants-baseline (next
  story, with CI-INSTR); a compile server started outside the view would read unseen (decide before
  GATE-HALF-BUILD-REUSE P4's RUSTC_WRAPPER); so_reads.py can hang on a dropped sync marker after a queue overflow;
  the overlay's cost on a miss is unmeasured; NIJI_SO_VIEW holds the unresolved root (only its presence is read);
  `unescape()` has no test; two `WIP:` subjects on the branch (122560a07, ac74f8259): squash on landing.

Jobs of run 3 (head `b63f0b456`, shiki): `product-cache-attribution-3-gate`, `product-cache-attribution-3-plants`
(plants file `handoff/PRODUCT-CACHE-ATTRIBUTION-3-plants.txt`), both rc 0. Gate: Direct tier, 10 suites ok, 971
passed, 0 failed; the products step beside the tests printed `read watcher on this build's own view of the tree`,
`trace cache stored f0f209ed…`, `product cache stored e7ef41b9… (1693 products)`, `step: so/total 918.4s` (one
wall-clock run on shiki, a cold miss on a new role, beside other steps: no comparison with mei's 179.7 s is
claimed). Plants: 5 of 5 caught (the fallback running in the namespace, a lost exit status, a lost signal, no
overlay, exec by path in the view). Step 0 on the inherited head: clippy and static rc 0.

## Runs 1-2 (superseded code head `3bfbc64fa`)

State then: COMPLETE. Gate green, the 6 plants caught, a store and a hit in agent gates. Run 2 changed no code: it
answered the coordinator's two conditions of #11853 (below) and sorted the jobs. Jobs then: mei
`product-cache-attribution-gate-e`, mei `product-cache-attribution-plants-e`, both rc 0.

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

None for this story after run 4 (review R2's two blocking findings fixed; the notes under "Run 4" and "Run 3" stay open).
Land (squash the `WIP:` subjects); then measure the CI-INSTR hit rate and take the recommendation above as its
own story, wiring so_view.py into bench's `run_so_as` (now safe on hosts without an overlay in a user namespace).
