# RELEASE-SNAPSHOT-1129B: snapshot 2026-11-29.2 of d6277baf0 through tools/snapshot/validate.py (leg 2, final)

## State
* Branch `task/release-snapshot-1129b`; head in the report json. Snapshot head `d6277baf0214fdb1e26faf47fdb2c8bebda80d7e`
  (GAPS-R), serial **2026-11-29.2**, previous 29.1 (545809dec). Stage-1 debs: keke `~/release-staging/snapshot-20261129.2/`.
* Agent side: `~/w/.scratch/RELEASE-SNAPSHOT-1129B/` (`st292/` this run: report.txt, verdict.json; `st291/` 29.1
  ingested; `hosts.toml`; `status.sh`; `tools/restart.sh` restarts the resumable driver; `run-full-1.log`).
* Kits `~/work/snap-20261129.2/` on shiki, mei, keke. Edits in leg 2 (the first run's defects, same on every host
  that has the file): `dup-listed-base.tsv` added (1127A's 3816-row list, sha256 fb854b2297fc228d; the hand runs
  read it from outside their kit); `y14r.sh` temp dir `/tmp/y14r-$$` (the label made the interpreter path 36 bytes,
  PT_INTERP has 28); `hdrdiff.sh` takes the libc6-dev deb inside a directory argument. Script:
  `.scratch/.../tools/kitfix1.sh`.

## Verdict: SNAPSHOT-READY d6277baf0 (109 pass, 2 advisory fail, 0 new, 100 recorded; wall 9915 s)
* hc attempt 1 failed 39 coexist configurations of GAPS-R's "rseq without <linux/rseq.h>" problems(). The check
  was at fault, not the headers. The coexist niji6-dev include dir links `linux -> /usr/include/linux` (also asm,
  asm-generic) and comes first on -isystem, so the check reached the kernel's rseq.h. Probes (Zen 1): links shadowed,
  0 failed of 138; fixed fragment on the dir with its links, 0 of 138. The check fix is
  38d2c8930 on this branch (plant rs29b-rseq-own-uapi-reached). Coordinator ruling #8946: rerun hc with the fixed
  fragment over the same debs. Done through kit `hc-overlay/<head>/` (hc.sh logs each overlaid file's hash);
  hc-2: 0 failed of 28544 on system, coexist and tree.
* Advisory FAILs g14b, g14bstock: rc 1 vs 29.1's unrecorded rc (A-13); same "bootstrap stopped rc=2" as 29.1.

## Decisions in force (this leg)
* allowed.toml entries may carry `serial` (one-time explanations). A-13 (g14b rc). A-8 (start-up counts: products-so.sha identical
  to 29.1's, the reference's own counts moved), A-9 (smoke PACK line, now masked), A-10 (install heading wording),
  A-11 (pull new-step), A-12 (sys/rseq.h's internal __NIJI_ guards, GAPS-R).
* Steps may carry `after` (order only, any rc); eetwet runs after y14r. fp writes to `{kit}/logs-fp`.

## Findings for the driver (not fixed here)
* `run --retry <ids>`: retrying a step still means editing its stamp's `inputs` (done for dupval, hdrdiff, y14r).
* A step input that lives outside the kit (dupval's base list) is not caught by `kit`/`lint`: steps should
  declare their kit input files, and `kit` should check that each one exists.
* The driver loads steps.toml once. After a steps.toml change it must be restarted (tools/restart.sh). Do not
  kill it with a pattern that matches your own shell.

## Exact next step
Publish 29.2 (coordinator). Land this branch (check fix, driver, allowed entries); remove `hc-overlay/` when copying
the kit (it is keyed to d6277baf0, so it never applies to another head anyway). Then the next snapshot is `validate.py run` plus `verdict` on the
copied kit (kit `~/work/snap-20261129.2/` is the one to copy).
