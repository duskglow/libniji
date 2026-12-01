# RELEASE-SNAPSHOT-1201B: snapshot 2026-12-01.2 (SECCOMP-ACCEPT-NR accept -> 43, COMPAT-OLD-VERSIONS-2-2-5)

## State: BLOCKED at step 1 (a refused command), nothing started

* Branch `task/release-snapshot-1201b`, based on origin/next `915c1dde6` (contains SECCOMP-ACCEPT-NR 915c1dde6 and
  COMPAT-OLD-VERSIONS-2-2-5 b8c88b31b: premise checked, true).
* The first command that reached the build hosts was refused by the session's permission layer
  ("[Unauthorized Access]"):
  `ssh -o BatchMode=yes keke 'ls -d ~/work/snap-202612* ~/release-staging/* 2>&1 | tail -5' </dev/null; ssh -o BatchMode=yes mei 'ls -d ~/work/snap-202612* 2>&1' </dev/null`
  (chained after local `git diff`/`git log`). Per the rules the step stopped there and was not retried in another
  form. Every NEEDED step (kits on keke and mei, the driver run, the VM proof on kanon, staging) needs ssh to the
  build hosts, so no job was started, no kit made, no state dir created. Nothing is running.
* Local finding: between 1201.1's head be4224934 and 915c1dde6 the only change under `tools/snapshot/` is
  allowed.toml (+36, 1201A's A-17..A-20); validate.py, steps.toml and the kit scripts are unchanged, so 1201A's
  scratch scripts (`kit.sh`, `setup.sh`, `start.sh`, `hosts.toml`, `only.txt` under
  `~/w/.scratch/RELEASE-SNAPSHOT-1201A/`) apply with the paths, serial and heads changed.

## Exact next step (once ssh to keke, mei and kanon is permitted for this story)

1. New scratch `~/w/.scratch/RELEASE-SNAPSHOT-1201B/`: copies of 1201A's `setup.sh`, `kit.sh`, `hosts.toml`,
   `only.txt`, `start.sh` with `1201A` -> `1201B`; setup copies only validate.py, steps.toml, kit.sh (the 1201.1
   role kit is already on keke at `~/work/snap-20261201.1-role`, no mei copy needed); kit.sh `--forbid be4224934
   --forbid 4695df006`.
2. Kits: keke `snap-20261201.1` -> `snap-20261201.2`, `snap-20261201.1-role` -> `snap-20261201.2-role`; mei
   `snap-20261201.1` -> `snap-20261201.2`. Mismatches 0, lint 0.
3. `validate.py run --state <scratch>/st012 --head <full sha of 915c1dde6 or later next> --serial 2026-12-01.2
   --prev ~/w/.scratch/RELEASE-SNAPSHOT-1201A/st011 --hosts ... --only "$(cat only.txt)" --wait --interval 60`,
   detached. Expect about 3.5 h (1201.1: 12410 s; cdiff on Skylake-SP is the critical path, about 2.4 h).
4. Expected NEW differences: accept() syscall 43 instead of 288; GLIBC_2.2.5 versions of exp2, expf, exp2f, logf,
   log2f, powf, pthread_getattr_np. Each explained one: its own allowed.toml commit.
5. Step 3 proofs on the staged debs (kanon VM from a COPY of yohane.img: dhcpcd control command, no type=1326;
   ssh login re-check; readelf --dyn-syms for the seven versions), then stage.

## Do not redo
* Premise check (done above).
