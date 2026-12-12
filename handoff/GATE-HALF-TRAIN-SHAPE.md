# GATE-HALF-TRAIN-SHAPE: gate-hours per landing under other train shapes (findings, planning)

Branch `task/gate-half-train-shape` (base next 458f0910e). Findings only: nothing in the gate, xtask, CI scripts or
ops was changed. Every number below comes from the ops DB (read-only), the CI gate logs, or a replay of that history.
Sources and scripts are listed at the end.

## Premise check (flagged #11790)

* **Window.** ops.db has no trains for 12-04..12-07. The "last 8 days" hold **4.7 days of trains**: 12-08T01:27Z to
  12-12T17:07Z, trains 1102-1284. That is 183 trains: 153 story trains, 30 empty, 240 landings.
* **Two regimes.** The premise's red rates by train size are real for the whole window. But 26 of the 35 red story
  trains came in 5 runs of consecutive reds that shared a carried rider:
  * 1127-1131: HEADERS-EXPORTED-PROTOTYPES-SWEEP, HEADERS-FORMS-FOLLOWUPS-2, LOADER-SMALL-PARITY
  * 1151-1154: five common riders
  * 1164-1167: HEAP-GROWTH-SPAN
  * 1179-1189: HEAP-RELEASE-EMPTY-2, 10 red trains in a row
  * 1215-1218

  Most of these were the start-up budgets: `instr cbench_startup/startup_instr_c` over 2237 in 17 trains, and the
  `release-profile start-up check` in 7. The same over-limit value repeated train after train. CI-CHARGE-CARRIED
  (infra #14, deployed 12-10T14:00Z, train 1195) ended that pattern. Since then the longest red run is 2.
* **Since train 1195** (2.1 days, 76 story trains, 130 landings), 9 trains were red:

| train size | 1 | 2 | 3 | 4 | 5 | 6+ |
|---|---|---|---|---|---|---|
| whole window, red / trains | 6/74 (8%) | 4/27 (15%) | 6/17 (35%) | 7/12 (58%) | 5/8 (62%) | 7/15 (47%) |
| since 1195, red / trains | 4/41 (10%) | 2/18 (11%) | 0/7 | 1/3 | 1/3 | 1/4 |

Coordinator ruling on #11790 (17:24Z): the challenge is accepted and **the regime since train 1195 is the basis**. The
whole-window columns stay for comparison. Train-size caps are dropped: the replay shows no gain.

## 1. Gate-hours per landed story (measured)

Gate-hours are the `ci-gate` job's wall time on mei (`jobs.wall_s`). CI wall is the train's start to end, which adds
compose, sync, attribution and report time.

| | trains | gate h | CI wall h | gate h / landing | share |
|---|---|---|---|---|---|
| **12-08..12-12 (trains 1102-1284), 240 landings** | | | | | |
| green story trains | 118 | 43.8 | 53.3 | 0.182 | 64% |
| red story trains | 35 | 14.2 | 20.7 | 0.059 | 21% |
| (innocents' share of red, pro rata by riders: 97 of 137) | | 10.1 | | 0.042 | |
| (suspects' share: 40 of 137) | | 4.1 | | 0.017 | |
| empty trains = canaries (27 green, 3 red) | 30 | 10.3 | 12.1 | 0.043 | 15% |
| **total** | 183 | 68.3 | 86.1 | **0.285 (17.1 min)** | |
| **since 1195 (12-10T14Z..), 130 landings** | | | | | |
| green story trains | 67 | 24.7 | 29.9 | 0.190 | 74% |
| red story trains | 9 | 3.6 | 6.4 | 0.028 | 11% |
| canaries | 14 | 5.0 | 6.0 | 0.038 | 15% |
| **total** | 90 | 33.3 | 42.3 | **0.256 (15.4 min)** | |

* **Innocent reruns.** A carried innocent rides the next train, which runs anyway, so its rerun costs latency more than
  extra gates. The real cost is wrong blame. **19 of the 40 red verdicts in trains were wrong**: the same head later
  landed green unchanged (a2.out). 14 of the 19 were 'several' file-overlap blames; 5 were 'one' (1129, 1184, 1271,
  1272). Each wrong blame sent the story back to its agent, and the same head rode again a median of 208 min later
  (125 min since 1195).
* **Red trains cost CI wall beyond the gate.** Train wall minus gate wall is 11 min per red train against 4.8 per
  green, and 19 min per red since 1195. The extra goes to attribution (`affected --reverse`) and base gating.
* **Empty trains are all canaries.** There are 30 in the window: 23 for an infra change (`ops infra-change`) and 7
  others (re-requested canaries and one stop-the-line).
  * The 12 on 12-10 judged 8 ops batches plus 4 re-requests (1196, 1198, ...).
  * CANARY-SCOPE-3 (infra #22, 12-11T10:36Z) now skips a canary for changes that cannot alter a verdict. After it
    there were 3 canaries in 30.5 h (1245, 1254, 1274): about 2.4 a day, roughly 50 min of CI a day.
  * 27 of the 30 were green. The 3 reds were 1122, a test-harness copy race, and 1148/1149, regcomp ENOMEM after
    GATE-HOST-QUIET: a real infra fault that the canary caught.
* **Story latency.** Measured from this head's queue entry to landing: median 63 min, p90 324. From submit to
  landing: median 3.2 h, p90 8.4 h. Since 1195: 61 / 324 min and 2.9 h / 9.9 h (a3.out).

## 2. Replay under other policies

`sim.py` is a trace-driven replay of the 263 heads (story, sha) that rode trains 1102-1284, entering the queue at their
real `queued_ci` times.

* **Truth per head.** GOOD means the head landed. BAD means it went red and never landed at that sha (21 heads; 5
  since 1195). This is conservative: a wrongly blamed head that its agent then changed counts as BAD.
* **A train is red** when it carries a BAD head, or by chance at the measured rate of transient reds. That rate is
  red trains with no BAD rider per full gate: 8/136 = 5.9%, and 3.1% since 1195.
* **Attribution as measured.** A BAD rider is blamed with p = 0.53, a GOOD rider wrongly with p = 0.20 (0.63 / 0.24
  since 1195). A wrongly blamed head returns after the measured median round trip.
* **Timing.** A full gate takes 25.9 min and a docs-only gate 0.9 min, plus 5.8 min of overhead per train. The real
  CI-unavailable windows, when heads queued and no train ran (17 windows, 8.8 h), are replayed. Canaries run at their
  real times and lengths.
* **Averaging and calibration.** Results are averaged over 40 seeds. The replay of today's policy gives 163 story
  gates against 153 real, and 0.315 against 0.285 gate h/landing (+7% and +10%). Its latency tail is shorter than the
  real one (p90 158 against 324 min): held, stacked and ruling-blocked stories are not modelled. **Read the rows as
  differences against the "current" row.**

| policy (gate h per landing; latency queue entry to land, min) | 12-08..12 h/land | Δ | lat med / p90 | since 1195 h/land | Δ | lat med / p90 |
|---|---|---|---|---|---|---|
| current (cap 8, attribution as measured) | 0.315 | | 54 / 158 | 0.316 | | 47 / 88 |
| cap 1 | 0.505 | +60% | 2046 / 2732 (saturated) | 0.465 | +47% | 642 / 1233 |
| cap 2 | 0.347 | +10% | 275 / 522 | 0.330 | +4% | 72 / 162 |
| cap 3 | 0.325 | +3% | 64 / 247 | 0.320 | +1% | 51 / 97 |
| cap 4 | 0.319 | +1% | 58 / 190 | 0.317 | 0% | 49 / 89 |
| split a red train in halves (bisect) | 0.331 | +5% | 139 / 831 | 0.317 | 0% | 49 / 111 |
| cap 4 + bisect | 0.336 | +7% | 223 / 823 | 0.318 | +1% | 52 / 117 |
| suspects confirmed alone before red (split by attribution) | 0.326 | +3% | 88 / 513 | 0.318 | +1% | 48 / 107 |
| red-history heads ride alone | 0.322 | +2% | 56 / 215 | 0.319 | +1% | 48 / 90 |
| red-history heads: at most one per train | 0.316 | 0% | 54 / 169 | 0.316 | 0% | 47 / 88 |
| a head carried once rides alone | 0.327 | +4% | 88 / 416 | 0.317 | 0% | 49 / 118 |
| perfect attribution (upper bound, not a policy) | 0.303 | -4% | 51 / 110 | 0.316 | 0% | 46 / 81 |
| **batch: wait for 2 heads, at most 30 min** | 0.285 | **-10%** | 60 / 179 | 0.280 | **-11%** | 53 / 87 |
| batch: wait for 3 heads, at most 30 min | 0.275 | -13% | 62 / 171 | 0.267 | -16% | 60 / 95 |
| batch: wait for 2 heads, at most 15 min | 0.298 | -5% | 53 / 164 | 0.302 | -4% | 48 / 81 |
| **canaries ride the next story train** | 0.296 | **-6%** | 47 / 107 | 0.300 | **-5%** | 44 / 64 |
| **batch 2/30 + canaries ride** | 0.259 | **-18%** | 53 / 129 | 0.251 | **-21%** | 51 / 76 |
| batch 3/30 + canaries ride | 0.249 | -21% | 60 / 149 | 0.243 | -23% | 59 / 75 |
| batch 2/30 + perfect attribution + canaries ride (bound) | 0.242 | -23% | 51 / 73 | 0.245 | -22% | 47 / 64 |

What the replay says:

* **Train-size caps do not pay.** CI starts a train as soon as anything is queued, so most trains are small already
  (mean 1.5 heads in the replay, 2.5 riders in reality). A cap only adds trains; cap 1 and 2 saturate the single CI
  host. Bisection and split-by-attribution add gates for every red multi-story train, and since 1195 they are rare.
* **Holding red-history heads.** A head whose chain had an earlier CI red is BAD 25% of the time, against 7% for the
  rest (20 heads); since 1195 it is 20% against 3% (5 heads). The predictor is real but small. Riding such a head
  alone costs more gates than the red trains it avoids.
* **What lowers gate-hours per landing:**
  * fewer green gates per landing: batch arrivals that come close together;
  * no gate that lands nothing: let the canary ride a story train.
  
  Red handling matters little now. Since 1195 it is 11% of gate-hours, and perfect attribution would win 0-4% of
  gate-hours. Its value is fewer wrong blames: p90 latency falls by about 30%, and each avoided wrong blame saves an
  agent round trip and a session.

## 3. Test selection in the train as it is now

* **How often a train runs the full set: every story train that is not docs-only.**
  * `settings.ci_gate_cmd` runs `cargo xtask affected --tier full --run`, then the release step (start-up checks) in a
    copy of the tree. The instruction check runs on keke in parallel.
  * The only narrowing is DOCS-ONLY-GATE (owner 11-16): static plus `affected --run --files`, about 1 min. That applied
    to 12 of 76 story trains since 1195 (16%) and 17 of 153 in the whole window.
  * So **64 of 76 (84%) ran FULL**. The reason is policy: GATE-DEV-NO-FULL (owner 11-19) gives per-fix gates the
    direct tier and leaves FULL to the train.
* **What the direct tier would select for the same trains.** I ran `cargo xtask affected --list --tier direct --files
  <the train's changed files>` with next 458f0910e's rules, on the union of each train's branch diffs against their
  merge base with the train's base. That is 76 trains since 1195, no timeouts; per-train lists are in
  `mei:~/w/s2-aff/`, summary in `aff.out`.
  * **40 of 76 (53%) still escalate to FULL.** Every train of 3 or more stories (17/17) escalates, as do 13 of 18
    pairs and 10 of 41 singles.
  * **The reason is almost always xtask/.** It is named in 37 of the 40 ("its commands are part of the gate"), and is
    the only reason in 14. The others: build configuration 9, generated table or input 8, path unknown to the
    selection 8, product crate or linker input 4, crates/abi 3, csys 2-3.
  * **24 trains (32%) would select a narrower set than FULL and are not docs-only.** Among them are 3 of the 9 red
    trains, and the failure was inside the direct selection each time:
    * 1272 and 1283: `niji-products::hot_text_products` is selected ("linked into libc.a, whose whole static image
      the start-up layout tests measure").
    * 1247: clippy on its crate, plus the release step, which runs in any case.
* **Finding, not a proposal.** Running the train at the direct tier would drop the FULL set's cross-crate coverage on
  the 24 trains. That 3 of 3 reds stayed caught is too small a sample to prove nothing is lost, so under this story's
  bar it is not proposed.
* **Lever for a selection story.** The cheapest selection lever the data shows is to narrow the xtask/ escalation:
  map xtask modules to the gate steps they implement. 14 trains were FULL only because of it, and xtask changes ride
  in 37 of 76 trains. That would help agent gates and train gates alike. It belongs with GATE-HALF-REPEATED-TESTS or a
  selection story, and needs its own plants proof (the xtask tests must still catch a broken xtask step).

## 4. Proposals, ranked by CI minutes saved per effort

The baseline is a CI train wall median of ~30 min, CI busy 21.2 h on 12-11, and ~51 landings a day (240 in 4.7 days).
None of these makes one gate shorter. They cut CI gate-hours per landing, which shortens the queue in front of each
gate. They do not change the agent gate (mei shares the host with agent roles, but that effect is not measured:
unknown, not zero).

**1. CANARY-RIDES-TRAIN (size S-M, ops/stopline.py + ops/ci.py; estimated, replay).** When a verdict-changing infra
change stops the line, the next story train, gated in full under the new infra, is the canary.

* **Policy.**
  * Green: the line restarts and the stories land.
  * Red: treat the base as unknown under the new infra. The existing base-gated-blame path gates next alone (that is
    today's canary) before anyone is blamed. Nobody is charged for an infra fault.
  * The emergency band and the red-canary rules stay as they are.
* **Saves.** Measured upper bound: canaries were 15% of CI gate-hours (0.038-0.043 h = 2.3-2.6 min per landing). At
  today's post-CANARY-SCOPE-3 rate of ~2.4 canaries a day x ~22 min, that is about 50 min of CI a day. Replay: -5% to
  -6% gate h/landing, and p90 latency falls 25-30% because the queue no longer waits behind an empty train.
* **Quality.**
  * A green story train under the new infra runs the same FULL gate on next plus the stories. It is a superset of the
    canary's proof: same host, same tree plus the branches.
  * The one new exposure: a fault that the infra change masks only in combination with a story. Today's canary has
    the same blind spot for later trains.
  * 27 of 30 canaries were green. The three reds would still be judged by next alone, as today.
* **Effort.** One code path, which reuses the base-unknown gate.
* **What a canary proves.** Canaries started 12-08 with CI-CONTROL, and all 30 are in this window. Each is a FULL gate
  of next alone under the changed infra: 12.1 h of CI wall in total, 29 triggered by an infra change or request and 1
  periodic ("120 min since the last canary").
* **How often one has caught something: 3 red of 30, and none is a confirmed infra fault.**
  * 1122 failed a page-fault bound test. The next canary, 1123, was green on the same tip; the cause recorded is a
    test-harness copy race. Its change (#4, a dispatcher matcher fix) is the kind CANARY-SCOPE-3 now exempts.
  * 1148 and 1149 failed `regex_enomem regcomp_out_of_memory...` under change #5, GATE-HOST-QUIET (a slots/hold
    change on mei). infra_changes #5 was then cleared by **story train 1150 green** (e0eb6cee9), not by a canary. A
    story train can already restart the line (`stopline.clear_by_train`: "a green train while stopped restarts the
    line"). That is today's precedent for this proposal. The cause of the ENOMEM red is not recorded.
* **Remaining change.** Most of the mechanism exists. What is left is that story trains wait while the line is
  stopped. The change: when a stop is only "an infra change awaits its canary" and the canary is not red yet, let the
  next story train run as the canary, with blame withheld until next alone has gated.

**2. BATCH-WINDOW (size S, ops/ci.py PACING; estimated, replay).** Start a story train only when 2 admitted heads are
queued or the oldest has waited 30 min. These are settings like `ci_batch_min=2` and `ci_batch_wait_min=30`, beside
today's cooldown and IO waits.

* **Saves.** Replay: -10% / -11% gate h/landing, about 1.8-2.2 min of CI gate per landing, or 1.5-1.8 CI h a day at
  51 landings a day. Median latency rises 5-6 min; p90 is flat since 1195 and +21 min on the pre-fix trace. The
  3-head/30-min variant saves -13%/-16% but costs 8-13 min of median latency.
* **Quality.**
  * Nothing is dropped: every landed tree is gated FULL as today, with the same tests and builds.
  * The trains are larger, and the replay counts the extra red trains that brings.
  * The 26-train red runs of 12-08..12-10 show how a larger train can carry a carried culprit. CI-CHARGE-CARRIED now
    breaks that loop; a batch window must keep it. Do not combine this with relaxing `ci_carry_max` or isolation.
* **Sequencing.** Do it after proposal 1, and check the gain against the GATE-HALF-* stories that shorten the gate
  itself: a shorter gate makes batching worth less.

**Together (1+2):** replay -18% (12-08..12) / -21% (since 1195) gate h/landing. Median latency moves -1 to +4 min;
p90 falls 158 to 129 and 88 to 76 min.

**3. Not proposed (findings):**
* **Train-size cap.** No value helps; keep `ci_train_max=8`, because cap 1-2 saturates CI.
* **Bisection.** It adds gates on every red multi-story train (+5% gate-hours on 12-08..12) and latency.
* **Red-history ride-alone.** The predictor is weak (5 of 20, 1 of 5), and it costs +1-2%.
* **Confirm suspects alone before charging.** It removes wrong blames but costs +1-3% gate-hours; on the pre-fix
  trace the bad heads it re-gates pushed p90 to 513 min.
* **Wrong blame is the open quality cost** (19 of 40 red verdicts in the window). Check the 5 wrong 'one'
  confidence blames first (1129, 1184, 1271, 1272):
  * 1271 and 1272 both failed `hot_text_products::init_data_c...`, and 1272 was a train of one whose head
    (STRPTIME-INPUT-CURSOR-3 3cc91045d) landed unchanged in 1278. That is a failure depending on the base or on order,
    and the no-flakes rule makes it a defect story of its own.
  * Every other wrong blame was a 'several' file-overlap heuristic, mostly on the start-up budgets.
  * This belongs to the attribution story (GATE-HALF-REPEATED-TESTS / attribution owners), not to train shape.

## Sources (everything is read-only)

* ops DB: `sqlite3 -readonly ~/state/ops.db` on chisato, tables `ci_trains` (id >= 1102), `jobs` (kind
  ci-gate / ci-instr, started >= 12-07T23), `ci_verdicts` (time >= 12-07T23), `events` (to_state in queued_ci,
  landed, red, submitted, closed, for the 297 stories in those trains), and `settings` (ci_*). The dump is at
  `/home/claude/w/.scratch/GATE-HALF-TRAIN-SHAPE/dump.json`, written by `scripts/dump.py`.
* Scripts in `/home/claude/w/.scratch/GATE-HALF-TRAIN-SHAPE/scripts/`:
  * `a1.py`: the section 1 table; output `a1.out`, and `a1_1195.out` since 1195.
  * `a2.py`: red runs, wrong blames, rides per head (`a2.out`).
  * `a3.py`: measured latency (`a3.out`).
  * `sim.py`: the replay. Final outputs are `sim4_1102.out` and `sim4_1195.out`; `sim3_*` is the same run without
    the canary-ride combinations.
  * `trainfiles.py`: per-train changed files (`trainfiles.tsv`).
  * `aff_list.sh` and `aff_classify.sh`, run on mei:~/w/s2 synced to next 458f0910e: per-train `affected --list`.
    The raw output is in `mei:~/w/s2-aff/<train>.txt`.
  * `aff_join.py` (`aff.out`).
* CI gate command: `settings.ci_gate_cmd`, copied to `ci_gate_cmd.txt`.
* CI logs named in `ci_verdicts.logs`, for example `mei:~/logs/ci-gate-6adbedc8c-1797090512.log` and its
  `.affected.log` (red train 1283).
* ops code, read only: `~/src/liella-ops/ops/ci.py` (policy docstring, `ci_train_max`, DOCS-ONLY-GATE),
  `ops/stopline.py`, `ops/infra_scope.py`.

## Next step

The coordinator rules on proposals 1 and 2 as separate change stories. Re-run `sim.py` on the newer trace once a
gate-shortening story lands, because FULL in the replay is the measured median gate.
