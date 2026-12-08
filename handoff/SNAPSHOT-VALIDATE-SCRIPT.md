# SNAPSHOT-VALIDATE-SCRIPT: snapshot validation as one scripted job

## State
* Branch `task/snapshot-validate-script` off origin/next 545809dec. New: `tools/snapshot/` (validate.py, steps.toml,
  allowed.toml, test_validate.py, README.md), `xtask/tests/snapshot_validate.rs` (runs the suite in the gate), and
  handoff/ (this note, the plants file, `SNAPSHOT-VALIDATE-SCRIPT-legacy-map.toml`, the report json).
* The coordinator ruled the scope (#8925): driver, verdict layer reproducing 1128B from its kept evidence, defect
  tests, a live run of quick steps on 1df640847. The full live run is the next real snapshot story (brief below).

## Decisions in force
* One Python driver, stdlib only. Steps and the allowed differences are data (TOML). The host classes (`role`,
  `zen1`, `skylake-sp`) map to machines through a hosts file that stays outside the repo. The driver runs where ssh
  reaches every class (the agent session), because the Haswell-EP role cannot ssh to the Skylake-SP host.
* A step's rule is `<key> <op> <int|prev>`. A value missing from the log fails, so NODATA never passes. `prev`
  conditions are skipped for a step that is new since the previous snapshot; its `new-step` difference is judged
  instead.
* A difference is a masked result line added or removed, an rc change, a kept row added or removed (cdiff
  diff.tsv, key = package, probe, class), or a new or gone step. A difference no allowed entry matches is new and
  stops the snapshot. Non-blocking failures are advisory.
* Jobs that measure several product builds (pNNN): only the newest product's lines are compared. Without this, 28.1's
  own 27.3→28.1 res0 step (+667 instructions) showed up as a false difference.
* RELEASE-SNAPSHOT-1129A's defects (coordinator note 03:29Z: #8930, #8934, #8935):
  * `run` refuses a host class whose `ram` dir is not on a RAM file system. The configure diff run on a disk dir
    was disk-bound at 1.1 packages a minute. Kept results go to the state dir on disk.
  * `lint` flags any kit script that calls jobrun. Only the driver starts jobs, and it waits by polling jobs.tsv.
  * A step's `outputs` are checked on the host when it ends rc 0. A missing one fails the step and blocks the
    steps that need it. `pull` declares tree.tgz, products.tgz and both debs dirs.
  * Tested on the real hosts: the live rerun passed the RAM check and started nothing; a hosts file with a disk
    `ram` dir was refused (rc 2).
* kcmp, tails and cmp13a/b: the driver's own comparison supersedes their DIFF lines (`results = '(?!)'`). cmp13
  keeps its missing-log check (the #8910 symptom).

## Proof (evidence under ~/w/.scratch/SNAPSHOT-VALIDATE-SCRIPT/ on the agent machine; logs copied from mei, keke, shiki)
* `ingest` of 1128A (28.1, 106 steps) and 1128B (28.2, 112 steps); unmapped labels 0.
* The verdict for 28.2 against 28.1 is `SNAPSHOT-READY 1df640847...`: 112 pass, 0 fail, 1 not run (`pull`, done by
  hand then). Differences: 0 new, 26 recorded (A-2 R4 rows x4, A-4 reserved-name removals x16, A-5 six first-run
  steps). That matches 1128B's hand verdict: every blocking step passes, every evidence job's rc equals 28.1's, and
  the configure diff has no new class. The final cdiff (436 packages, 100 rows each side) gives only the R4 move.
* Superseded first attempts, judged the same way, fail:
  * 1128B: cdiffg14-1 (NODATA), cmp13b-1 (5 missing logs), kcmp-1 (rc 2), giving `NOT-READY: cdiffg14, cmp13b, kcmp`;
  * 1128A: yb11-1 (diff 27, lost links) and ystage2cmp-1 (rc 4, logs-* not copied).
* Live, on the Skylake-SP host with 1128B's kit and debs: hp, hp2, hp3, yb6, yb8, yb11. Each ran as its own jobrun
  job, ended rc 0, and gave the same counts as 1128B with 0 differences against 28.1 (wall 97 s, job 71 s). A
  rerun started nothing.
* 1128B for comparison: first job to last job 12,476 s (3.5 h wall), 38,248 s of job time, agent session
  20:51Z-00:00Z.

## Open
* The kit is not parameterised yet. 1128B's kit carries literal heads, serials and labels (sed-rewritten each run),
  and `validate.py lint` reports them. On the Skylake-SP kit's top-level scripts and lists plus `yu/` (every other
  dir excluded): 707 problems in 134 files (624 story or label literals, 30 serials, 18 heads, 35 bash constructs
  under sh). The units2 and g14m scripts `rm -rf` fixed RAM dirs named after their run.
  Until the kit takes `SNAP_*` variables, a run whose inputs differ from the kit's literals is wrong. That is why
  only quick steps ran live, on the inputs the kit was written for.
* Step invocations were taken from 1128B's run and chain scripts; only the six live steps have run through the
  driver. `pull` (role → zen1 copy) was a hand step and has no kit script yet.

## Next story brief (for the coordinator)
> RELEASE-SNAPSHOT-<date>: validate origin/next with tools/snapshot/validate.py, end to end.
> Premise: SNAPSHOT-VALIDATE-SCRIPT landed the driver; this run is its first full use, so part of the run is
> porting the kit.
> 1. Kit: on each host, `validate.py kit ~/work/RELEASE-SNAPSHOT-1128B ~/work/snap-<serial> --exclude debs
>    --exclude tree --exclude tree.tgz --exclude products.tgz --exclude 'keep*' --exclude '*.sha' --exclude
>    'smoke-*' --exclude '*.out'` (mismatches must be 0). Then replace every literal that `validate.py lint
>    <kit> --forbid 1df640847` reports with the `SNAP_*` variable it stands for (SNAP_HEAD, SNAP_HEAD12,
>    SNAP_SERIAL_COMPACT, SNAP_PREV_KIT, SNAP_LABEL, SNAP_RAM, ...), including label lists. Fixed RAM dirs become
>    `$SNAP_RAM/<step>`. Write the missing `pull.sh`. lint must report 0. This is the last edit by hand; later
>    runs copy this kit.
> 2. Previous: `validate.py ingest` 1128B's logs (legacy map in handoff/SNAPSHOT-VALIDATE-SCRIPT-legacy-map.toml;
>    `--file cdiff=<1128B keep/cdiff-1/diff.tsv>:diff.tsv`) into a disk state dir for 28.2.
> 3. `validate.py run --state <disk dir> --head <origin/next> --serial <next free> --prev <28.2 dir> --hosts <file>
>    --wait`, started detached from the agent session. Stop it and rerun at will: done steps are not redone.
> 4. `validate.py verdict`: read report.txt; investigate only FAIL lines and NEW differences. A NEW difference
>    that is explained goes into tools/snapshot/allowed.toml as its own reviewed commit. Compare with
>    RELEASE-SNAPSHOT-1129A by hand if it ran.
> 5. Stage and cut as before when the first line is SNAPSHOT-READY.
> Hand back: the verdict's first line, report.txt's FAIL and NEW lines, wall time and calls against 1128B
> (12,476 s wall).
