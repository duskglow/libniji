# RELEASE-SNAPSHOT-1129B: snapshot 2026-11-29.2 of d6277baf0 through tools/snapshot/validate.py (leg 1 of 2)

## State
* Branch `task/release-snapshot-1129b` (origin/next d6277baf0 + driver fixes, allowed A-6/A-7, plants file, this note).
* Snapshot: head `d6277baf0214fdb1e26faf47fdb2c8bebda80d7e` (GAPS-R), serial **2026-11-29.2**, prev 29.1 (545809dec).
* Agent-side files (outside the repo) under `~/w/.scratch/RELEASE-SNAPSHOT-1129B/` on the agent machine:
  `hosts.toml` (role shiki sh1 jobs 3, skylake-sp mei jobs 16, zen1 keke jobs 10, agent local jobs 1), `st291/`
  (29.1 ingested: 110 steps, map.toml, cdiff diff.tsv kept; self-verdict SNAPSHOT-READY), `st292/` (this run's state),
  `run-full-1.log` (driver log), `status.sh` (one-call status: `sh status.sh [sleep] [lines]`), `agent-logs/` (relay).
* Kits `~/work/snap-20261129.2/` on shiki, mei, keke: copied from 1129A's with `validate.py kit` (mismatches 0),
  pruned to what the steps reach, literals ported by port.py (one time), lint 0 on all three (input/output trees
  excluded: `lint2.sh` in `~/work/RELEASE-SNAPSHOT-1129B/tools/` on each host lists the excludes). This is the kit
  later runs copy. Also `~/release-staging/snapshot-20261129.2/` on keke (stage-1, 9 debs + SHA256SUMS + MANIFEST).
* At 07:11Z: 51 pass, 5 fail, 37 ready, 18 running. Passed so far incl. smoke (717 s), debs, gate-2, plants (snapshot's,
  rc 0), relay, pull, stage, install-2, **rseq (GAPS-R units: 10/10)**, cdiffg14, units2, g14m. cdiff (2 h, started
  ~06:40) is the long pole.

## Decisions in force
* Driver changes (commits 38f25f3a4, 047fa23d0, 17914f0b5): detached start no longer holds ssh; agent class
  (ssh = "local", bash) + relay step; peer vars SNAP_SSH_/SNAP_KIT_<CLASS>; per-class `jobs` cap; longest-first
  start by prev wall; lint: POSIX not bash, C/Ada comments skipped, subtree excludes; install/pkgdiff need stage;
  units = `bash units/run.sh`. cmp13a/cmp13b/tails/kcmp dropped (A-7), rseq/relay new (A-6).
* gate.sh: `~/bin/gate` drops the environment, so gate-body.sh takes the role tree as `$1` (gate-1 rc 2 -> gate-2).

## Findings for the driver (hand steps this leg did)
* Retrying a failed step: I set its stamp's `inputs` to a dummy so the next tick restarts it as attempt n+1 (gate).
  Fix: `run --retry <ids>`. A first driver hung on the start bug and its smoke stamp was written by hand (stamp.py).

## Open (look only at these)
* Blocking fails: **hc** (log shows 26874/26874 ok, 0 lines differ; log is binary for grep: check the stamp rc and
  the extract `header_check: N failed of` — likely a log-format/rule mismatch, not a product failure).
* Non-blocking: fp rc 2 (29.1 rc 1; `logs-fp/names.txt` missing: fp.sh expects logs-fp in its cwd), dlcd, y14,
  heapnode rc 101 (by design, = prev). gn's ref/u2-1127b link dangles on mei (gn non-blocking; rc 1 at 28.2 too).
* My gate/plants on the final head: shiki `release-snapshot-1129b-gate-2`, `release-snapshot-1129b-plants-2`
  (plants-1: 7 CAUGHT + 1 WARN-NO-MSG, fixed by 17914f0b5; gate-1 killed when I resynced).

## Exact next step
1. `ssh shiki '~/bin/jobwait release-snapshot-1129b-gate-2 release-snapshot-1129b-plants-2'` (expect 8 CAUGHT).
2. The driver was stopped at hand-back. Restart it (resumes; done steps are not redone, running ones are polled):
   `cd <worktree> && setsid nohup python3 -I tools/snapshot/validate.py run --state $S/st292 --head d6277baf0214fdb1e26faf47fdb2c8bebda80d7e --serial 2026-11-29.2 --prev $S/st291 --hosts $S/hosts.toml --wait --interval 60 >> $S/run-full-1.log 2>&1 < /dev/null &`
   with `S=~/w/.scratch/RELEASE-SNAPSHOT-1129B`. Wait with `sh $S/status.sh 570`.
3. When it exits: `python3 -I tools/snapshot/validate.py verdict --state $S/st292 --prev $S/st291`; read report.txt's
   first line, FAIL and NEW lines only. Explained NEW differences -> allowed.toml, one commit each.
4. SNAPSHOT-READY -> the stage is already in keke `~/release-staging/snapshot-20261129.2/`; report per the brief
   (wall: first job 05:59Z; 1128B was 12,476 s; calls this leg 170).
