# GATE-HOST-QUIET: no new story job on the CI gate host while a train gates

Ops change, delivered as a patch for the coordinator to review and deploy (ruling #9613, coordinator note on #9619).
The slot queue lives in liella-ops (`vm/slots`), which story runs may not edit, so the change is here as a patch with
its test. Premise: GATE-TREND-1209. The CI gate's nextest run wall grows about 5.6 s per unit of load1 (r=0.58,
n=54). Quiet light trains after 12-08 took 18.1-18.6 min, against a median of 23.5 for all light trains after 12-08.

## The change (`GATE-HOST-QUIET/ci_hold.patch`, against liella-ops `vm/slots` f6ffb31, md5 75600d30ecb7)

* A switch, `~/slots/ci_hold`, is honoured only when it holds exactly `1`. If it is absent, `0` or anything else, the
  queue decides exactly as before. Set it only on the CI gate host (`ci_host`, the ops setting).
* With the switch on, the hold is active while any `ci-gate*` line (label after the `shared:`/`timing:` prefix) is in
  the host's queue, waiting or running. During the hold, no waiting job starts except these:
  * CI-line and coordinator labels (`ci-`, `merge-`, `b4N-`, `baseline-`, `*-calib-`);
  * class U (urgent, with a reason).
  Running jobs finish. A held waiter is never the queue head, reserves nothing and is never backfilled, so a starved
  story job cannot reserve cores ahead of CI jobs. It keeps its ticket and starts in its usual order once the gate
  line leaves the queue.
* Story gates, plants and probes, and agents' foreground `shared:cargo_*` jobs on the host's roles, all wait. A
  story's jobs run on its role's host, so "go to another host" means the dispatcher admits the next stories elsewhere.
  This patch does not change dispatcher placement. If the measured waits call for it, the next step is a placement
  rule that skips `ci_host` roles while a train gates.

## Rollback

`echo 0 > ~/slots/ci_hold` on the CI host. It takes effect at the next grant decision, and held jobs then start in
ticket order. The patched script with the switch off is behaviour-neutral (test case 2), so reverting the script is
optional: reinstall f6ffb31's `vm/slots` with the usual deploy.

## Deploy (coordinator)

1. Apply the patch to liella-ops `vm/slots` and add `GATE-HOST-QUIET/test_slots_ci_hold.sh` as `vm/test_slots_ci_hold.sh`.
2. Deploy `slots` to the build hosts (the switch stays off everywhere), then `echo 1 > ~/slots/ci_hold` on <ci_host> only.
3. Run `ops infra-change "slots ci_hold on <ci_host>" --paths vm/slots <ci_host>:~/slots/ci_hold --rollback "echo 0 > ~/slots/ci_hold on <ci_host>"`,
   followed by the canary train.

Status (GATE-HOST-QUIET-2, 12-09): done by the coordinator (ruling #9635). The liella-ops `vm/slots` bc4313b is
byte-identical to this patch applied to f6ffb31; the job below checks that, and the build hosts' installed `slots`
has the same md5. The switch is on for the CI gate host only, recorded as infra change #5 with its rollback.

Install `slots` by rename (`tools/deploy_vm.sh`: copy to a temporary name, then `mv`), never by overwriting it in
place. Bash reads a running script as it goes. An in-place overwrite at 08:03 made a `slots` instance that was
already running read the new file from its old byte offset. It reached `pkill -P "$wpid"` outside its branch and
exited with `wpid: unbound variable`, which turned a clean `cargo xtask clippy` into the last run's red hand-back
check. Old line 392 (`fi`) ends at byte 28414; from that offset the new file reaches that `pkill` at line 396, the
line the error names.

## Canary (from the CI host's slot log, 12-09; the 10-train measurement stays owe #364)

Two CI gates have run since the deploy. During each gate window no job started on the host except CI jobs.
* Gate 1, 10:24-10:38, train rc 1, so its wall is not comparable. Two story jobs that were already running finished,
  as designed. Three story jobs arrived during the gate and were held 3.4-3.6 min each, 10.6 story-minutes in all.
  All three started at 10:38:45, one second after the gate ended.
  One of them, a story gate, then failed in 0.25 s with `xtask affected: no git history and no .changed list`.
  That is the state of its role's tree. The hold only delayed the start; nothing shows that the hold caused it.
* Gate 2, 11:44-12:03 (18.9 min, rc 0): no story job was queued or running, so nothing was held.

## Tests (`GATE-HOST-QUIET/test_slots_ci_hold.sh`, no VM needed)

The test has 16 checks covering these cases:
* story job held while the gate runs, while a CI job starts;
* switch absent, 0 or garbage gives the old decision;
* no gate queued: story jobs start;
* gate waiting: no story backfill beside it, and the gate starts when its cores free up;
* a starved story job is held and is not the head;
* small lane;
* class U and `baseline-` are not held;
* a story label that only contains `ci-gate` does not hold.

Plant: the unpatched script fails 4 of the 16 (the hold cases that discriminate). The patched script still passes
`test_slots_prio_reserve.sh` (7 ok) and `test_slots_wide.sh` (9 ok). `test_slots_watch.sh` (run path, untouched) fails identically
before and after on a host below the 15 GB disk floor. Job: the build host `gate-host-quiet-slots-tests3` (rc 0).
After the deploy, job `gate-host-quiet-2-slots-deployed` repeated these checks against the deployed script
(bc4313b) and the base (f6ffb31). It also checked that the patch output and the deployed script are identical, and
that liella-ops' committed `vm/test_slots_ci_hold.sh` matches the one here.

## Coverage unchanged

Only placement changes. The gate's selection, commands and tests are untouched. To check a train before and after,
compare the nextest `N tests run` counts and the step list.

## Measurement (owned by the coordinator, owed): the next 10 Full trains

Report light and heavy trains separately against the GATE-TREND-1209 tables:
* gate wall, CPU and nextest run wall (the `Summary` line);
* the added story-queue wait: for each story job on <ci_host> whose wait overlapped a ci-gate line, minutes waited minus
  the pre-change median wait for that job kind. The `slots` CLAIMS log and `jobs.tsv` start times give both. Also
  report the total in story-minutes per train.

Decision rule (ruling #9613): if the added story-minutes per train exceed the train-minutes saved times the stories
waiting on the train, try a cap of N=2 story slots, or revert.
