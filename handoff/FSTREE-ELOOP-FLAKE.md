# FSTREE-ELOOP-FLAKE: why the reference's stat chain stopped at l35 / l20

**State:** branch `task/fstree-eloop-flake` (from origin/next), code head `6a46add76` (+ this note). Role shiki:~/w/sh4.

## Cause (reproduced, black box)
Ruled out by reading the code: chains shared with another run (each side's scratch directory is its own,
`target/test-oracles/fstree-<side>`, recreated by `fstree_run.sh`; a clash would answer ENOENT, not ELOOP);
a symlink in the base path (the probe stats `rp/ch/l<k>` relative to the scratch directory, `pwd -P`);
stale state in the retry (each retry is a fresh `stat`). libniji's `realpath` (`crates/core/src/fs/canon.rs`)
and the reference's realpath line follow one link per lookup, so neither is exposed.

Reproduction on shiki (kernel 6.8.0-151, 12 cpus; chain on tmpfs, where dentries are pinned, so no reclaim;
no memory limit; no root). Scratch programs (not in the repo): a loop that stats `rp/ch/l0..l41` (the probe's
fixture) 50000 times, alone and next to 4 `mount`/`umount` loops of a tmpfs, each in its own `unshare -r -m`
namespace. Job `fstree-eloop-repro2`:
- control before and after (2M walks each): 0 early failures;
- with the 4 mount loops: 17166 early failures, all ELOOP, for exactly l20..l39 (21-40 links; 747-1072 per chain,
  about 1 walk of those chains in 60), none for l0..l19; 2-31 per chain failed 4 tries in a row (the CI pattern:
  "retried: ELOOP"). l40/l41 always ELOOP.
- (repro1, with a fixture bug that made every chain ENOENT: 5580 of 2M walks answered ELOOP under the mount loops,
  0 without.)

Model (black box): when something invalidates the kernel's walk while it runs (a mount-table change anywhere
on the host, in any mount namespace, or, FSTREE-STAT-ERRNO, a dentry evicted under memory-cgroup reclaim), the
kernel walks the path again and the links of both walks count toward the 40-link limit; n links can then
exceed 40 iff 2n > 40, i.e. l20..l39. Matches every observation: CI l35 and l20, FSTREE-STAT-ERRNO's l22..l39,
never below l20. The trigger is host-global; in the gate ~54 test files create namespaces or mount in parallel.
Real programs can see this rare ELOOP too (a 21-40-link lookup under concurrent mount activity); it is the
kernel's, not libniji's to fix.

## Fix (coordinator ruling on #9791: option A)
- `fstree_diff.c`: an ELOOP before l40 is asked again until a walk resolves the chain, at most
  `STAT_CHAIN_ASKS` = 10000 walks per chain (a resolve is never spurious); other errnos are not asked again; l40
  is asked once. stderr: `stat chain: <n> walk(s) asked again after an ELOOP before l40; <k> chain(s) resolved`.
  The output line is unchanged (record `spec/behaviour/fstree.glibc.txt` untouched); a persisting ELOOP still
  prints ` (retried: ELOOP)` and fails the test.
- `fstree_products.rs`: doc and fault text updated; the probe's `stat chain:` stderr line is now shown (eprintln)
  on a passing run, so a loop can see the re-asks.
- Decision `records/decisions/D-13/D-13.18.toml` (reserved), amends D-13.16.

## Plants (`handoff/FSTREE-ELOOP-FLAKE-plants.txt`)
drop-errno, drop-index, errno-lost (as FSTREE-STAT-ERRNO's, package now `niji`), reask-at-limit (l40 asked again
-> suffix -> caught). The re-ask path itself runs only when the kernel answers an early ELOOP (needs concurrent
mount activity), so it is proved by the loop job under mount loops, not by a plant.

## Jobs (shiki, all on code head 6a46add76; later commits touch only handoff/)
- `fstree-eloop-flake-gate3`: direct tier, 11 suites, 800 tests passed (fstree_equals_the_reference PASS), static ok.
- `fstree-eloop-flake-plants3`: 4 of 4 CAUGHT.
- `fstree-eloop-flake-loop`: 200 runs in a row green (16:20-17:35Z). The loop ran on shiki, not the CI gate
  host (story jobs are kept off it, GATE-HOST-QUIET), under a parallel `cargo build --release --workspace` loop AND
  4 unprivileged mount/umount loops (the reproduced trigger, harsher than the gate). 122 of the 200 runs had a
  stat-chain walk asked again (either build), 555 walks in all, up to 11 in one probe run; every one resolved.
- Superseded: `fstree-eloop-flake-gate`, `-plants` (stopped to add the stderr line), `-gate2`, `-plants2` (started
  on the old tree after a BUSY sync; stopped).

## Next step
Coordinator: read gate3, plants3 and the loop; land.
