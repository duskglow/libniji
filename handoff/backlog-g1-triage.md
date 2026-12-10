# BACKLOG-G1-TRIAGE: open pipeline backlog items against current next and liella-ops main

Branch `task/backlog-g1-triage`. Checked 2026-12-10 ~02:35-03:30Z against libniji `origin/next` 611a2680a and
liella-ops main 1127979, plus the live ops.db on chisato (read-only), with read-only ssh checks on keke, mei, shiki
and kanon. Source: liella-ops `state/SPINUP-BACKLOG.md`, section G1 (43 items left after the 12 already briefed on 12-10)
and the pipeline items of G7. No code changed anywhere.

**Read this first (premise check):** a full triage of the same backlog already exists, liella-ops
`state/SPINUP-TRIAGE-1208.md` (12-08, 131 items -> 48 proposed stories; LOG.md line 1353). My brief does not mention it.
Of the 18 G1/G7 tooling stories it proposed, 6 were submitted and landed (CI-CONTROL, COST-TEST-COUNTS,
LAYOUT-VERDICT-CACHE-NEWLINE, COUNT-ENV-LENGTH, BENCH-COMPARE-LIBC, REPO-HOUSEKEEPING (partial)). The other 12 were
never briefed. No brief file exists under those names. Where the remaining evidence still holds, I reused the 12-08 story names so the two
records line up. I disagree with the 12-08 file on two items: #211 (it says done or obsolete, but the release step still runs
`cargo test`) and #29 (it proposes a story, but no run has had NULL costs since 11-20).

Classes: DONE (fixed by a later change), OPEN (still true, with a brief under `handoff/backlog-g1-triage/`), MOOT (no
longer relevant). The priority suggestions are weighed against the open trends: story gate +54% and plants +253% against the anchor.
None of the OPEN items below is a lever on either trend. The gate and plants levers already have stories
(GATE-TREND-1209 series, PLANTS-NO-PRODUCTS-REBUILD-2, REPEAT-BUILD-ONCE, PLANTS-BASELINE-TIMEOUT), so the
priorities stay below those.

## G1

| item | class | evidence | size | prio |
|---|---|---|---|---|
| #22(a) bench libc.so.6 column | DONE | BENCH-COMPARE-LIBC-2 landed (merge 6e84a509c, 12-09) | - | - |
| #22(b) xtask affected unit tests ~1000 test-s | DONE | profiled and cut: GATE-XTASK-TESTS-PATH (528ddc705: xtask unit run 534 -> 370 s), HEADER-CHECK-PROBE-CACHE (afce6a22f, 89681a233); the remaining xtask step is the GATE-TREND-1209 series' (STORY-GATE-CPU-SPLIT-2, #9713/#9714) | - | - |
| #29 runs killed at wall time: NULL calls/cost | DONE | ops.db `runs`: 0 of 151 ended runs 11-24..11-30 and 0 of 191 since 12-01 lack cost_usd or calls; 8 rows 11-16..11-19 do (history only; governor estimates them). Owe #317 (token undercount) is separate | - | - |
| #32 impact dedupe, gain direction | OPEN | `ops/tripwire.py:79` `is_gain` counts any measured `before != after` as a gain (a regression or a size cost counts); no dedupe of entries carried from an earlier run | M | 76 -> TRIPWIRE-HONEST-GAINS |
| #34 draft_continuation: mark carried numbers to-recheck | OPEN | no recheck/to-recheck marking in `tools/draft_continuation.py` or `tools/brief_continue.py` | S | 60 -> CONT-RECHECK-AND-REMOVE-HOLDS |
| #36 deploy jobwait to other hosts | OPEN | `vm/jobwait` sha 5c4d961fac96: keke, mei and shiki match; kanon has 3157929646b7 (stale; lent to Aqours); alma, hayase, nijika: host key refused from chisato; natsumi: no DNS | S | 66 -> HOST-TOOL-VERSIONS |
| #58 keke ~/bin/probe predates tools/probe/probe | OPEN | keke ~/bin/probe (11-21, sha 39808391993a, 0 `--niji`, header still uses the former project name) differs from next `tools/probe/probe` (59a5618b5616, 6 `--niji`); `tools/probe/remote.sh --install` has no version check | S | 66 -> HOST-TOOL-VERSIONS |
| #62 snapshot publish alert until the tag exists | OPEN | `ops/dispatcher.py:2140-2148` raises "publish it now" once at the hand-back; nothing keeps it open until the GitHub tag exists | S | 62 -> SNAPSHOT-OPS |
| #67 CI keeps oracle values; warm vs undecided | DONE | CI keeps target/test-oracles between trains (CI-CONTROL triage note, LOG 12-08 06:25Z); `crates/math/tests/support/oracle_values.rs:16-22`: a canary recompute on load, and an undecided query is never stored (ORACLE-VALUE-CACHE, 90db37d78) | - | - |
| #70 products ignore CARGO_TARGET_DIR | OPEN | `xtask/src/so.rs` writes `root.join("target/product")` at 10 sites (2232, 2600, ... 4350) whatever CARGO_TARGET_DIR says | S | 50 -> PRODUCTS-DIR-TARGET |
| #75 layout data bins name NEW/GREW objects | OPEN | `xtask/src/binbudget.rs`: text bins diff against `NIJI_LAYOUT_BASE_BINS` (`fmt_grown`, :196); `data_verdict` (:395) takes no base | M | 55 -> LAYOUT-BINS-VS-BASE |
| #79 PAIR_BOUND cannot ratchet | DONE | 9d715f370 (COST-TEST-COUNTS): the gate records the pair count (skip_note::measured), PAIR_BOUND 2100 -> 1662 | - | - |
| #82 1-second probes wait behind gates | MOOT | the probe service runs straight over ssh, outside slots (`tools/probe/remote.sh:47` exec ssh; `probe` uses its own flock); mei has small_lane 7. No queue measurement exists: re-open it only if a probe job is seen waiting again | - | - |
| #96 tripwire flap | MOOT | "if it repeats": LOG.md records no repeat (the only "flap" entry is 10-23, a disk alert) | - | - |
| #106 put ~/bin/probe under version control | DONE | it is versioned in libniji `tools/probe/probe`, deployed by `tools/probe/remote.sh --install`; the stale keke copy is #58 | - | - |
| #117 gate and plants in one role at once | DONE | plants build in their own copies (`<dir>/src`, `<dir>/src-<k>`; docs/plants.md:18-21, PLANTS-COPIES), so they no longer rebuild under the role's gate | - | - |
| #131 (a) story jobs on CI role paths, (b) ci-* label promotion | OPEN | (a) `vm/jobrun` has no check for ci-z, ci-instr or ci paths; (b) `vm/slots:59` `promo()` and `:211` still promote any label starting `ci-` | S | 72 -> ROLE-JOB-GUARDS |
| #138 ci-instr import decision | MOOT | its premise (ci-instr ~27-36 min, the long pole) changed: CI-INSTR-COUNT-ONE-PASS (counters 559 -> 82 s) and CI-INSTR-COUNTED-PATH (rounds 404 -> 27 s), both 12-08 | - | - |
| #139 (a) verdict cache newline, (b) sync_role dirty= | DONE | (a) 8d3a45f78 (LAYOUT-VERDICT-CACHE-NEWLINE); (b) `tools/sync_role.sh:3,33` writes `dirty=` into .synced | - | - |
| #140 keke wl_prep.sh stale | OPEN (residual) | keke `~/wl/bin/wl_prep.sh` dated 10-10 (8bfc687e45e4, repo 8829460da821); the repo wl tools now install versioned `~/wl/bin/v-<hash>` (validation/wl_alloctrace.sh:58), so this copy is an unremoved leftover | S | 66 -> HOST-TOOL-VERSIONS |
| #143 ops remove leaves holds stranded | OPEN (residual) | same-chain holds move to the live head (`ops/store.py:346`, 12749fe), and a hold on a closed story with no later link now auto-releases with an alert (a82a490, 12-10). A story of another family held on a removed continuation X-2 is released, not re-pointed to X | S | 60 -> CONT-RECHECK-AND-REMOVE-HOLDS |
| #146 one reviewed way to copy products between hosts | OPEN | no copy tool in libniji or liella-ops tools (no sha256-checked copy script besides snapshot_publish.sh); no rule in rules/developer-flow*.md | S | 50 -> LAB-COPY-TOOL |
| #153 Stacks-on submit does not move chain holds | DONE | submit chains a numbered continuation onto its red base (`ops/store.py:310-318`, a3257f1); bed28c1 (11-22) fixed bases whose own id ends in a number (the INTERNAL-ALLOC-ROUTING-3 case) | - | - |
| #157 transcripts.rs without iconv | DONE | TRANSCRIPTS-SKIP-NO-ICONV (44bcfab5c) | - | - |
| #160 hot_text bounds conflict | DONE | HOT-TEXT-BOUNDS-TABLE-2 (e465fef38): bounds in a keyed table, one row per line, so the merge_next re-measure half is no longer needed | - | - |
| #163 Yohane-fix alert says "cut a snapshot" | OPEN | `ops/yohane_landings.py:66` still says "Cut a snapshot"; state/SNAPSHOT-PROCEDURE.md:80-83 says two slots a day and "include it in the next slot" | S | 62 -> SNAPSHOT-OPS |
| #169 PRODUCTS-ONE-BINARY | OPEN | next has 73 `crates/*/tests/*_products.rs` targets (the item said 71); the story was never briefed (only PRODUCTS-HARNESS-SHARED landed) | M | 62 -> PRODUCTS-ONE-BINARY |
| #170 xtask test-binary build; nextest run-once premise | MOOT | GATE-XTASK-TESTS-PATH measured the step's time as running, not building (build 126 s after a touch); TVA-XTASK-RUN-ONCE re-checked the premise; the xtask step is the GATE-TREND-1209 series' now | - | - |
| #186 affected load follow-ups | DONE | AFFECTED-SELECTION-FOLLOWUPS (0037256cf): support text apart, prefilter before the hash (`xtask/src/affected.rs:429`) | - | - |
| #190 CI stop flag before a train | DONE | CI-CONTROL (2bcd9f0; `ops/ci.py:108,723`) | - | - |
| #192 two deep-nesting test binaries | DONE | 2a1b44e68 (REPO-HOUSEKEEPING) folded them; neither file is on next | - | - |
| #196 /mnt/zram per-story scratch | DONE | tools/prune_scratch.py every 2 h on keke, mei, shiki and kanon (owe #72, LOG 11-20); mei /mnt/zram at 22% now | - | - |
| #200 #201 #202 #205 stop-the-line, infra-change, checked overrides, base red | DONE | CI-CONTROL deployed 12-08 (2bcd9f0, merge 6ffe59d; ops/stopline.py, overrides.py, `ops infra-change`, `ops/ci.py:106,1460`) | - | - |
| #204 chain-cost tripwire (#8157) | OPEN | `ops/tripwire.py:46` thresholds are 3 continuations, 8 agent-h, 3 reds, excused by any gain in 24 h; ruling #8157 says 5th story, $20 cumulative or 8 legs with no **landed** measured gain, and re-arm on a landed gain or a continue review. No cost-in-$ threshold exists | M | 76 -> TRIPWIRE-HONEST-GAINS |
| #211 release step cargo test vs nextest | OPEN | live `ci_gate_cmd` (ops.db settings): the release step runs `NIJI_FULL_PROFILE=1 cargo test -p niji --test hot_text_products` (one process), while the full run uses nextest | S | 64 -> RELEASE-STEP-NEXTEST |
| #215 plants rebuild whole products per plant | DONE | PLANTS-REBUILD-ONLY-NEEDED (39aaa5297), PLANTS-NO-PRODUCTS-REBUILD-2 (46a9a7d48) | - | - |
| #233 SYSTEMIC counts stories, not trains | OPEN | `ops/systemic.py:59-71` collects story stems per signature; one red train of 3+ members trips it | S | 76 -> TRIPWIRE-HONEST-GAINS |
| #247 review hbc_new_test_bin enforce | DONE (review answered here) | ops.db events since 11-24: 0 story reds caused by the rule; 5 stories met an in-loop handback-check red and fixed it in the loop. Far under ~1 a day: keep `enforce` (coordinator records it) | - | - |
| #271 slice-contract ruling re-asked per continuation | OPEN (low) | `xtask/src/precheck.rs:33-35` has no carry of an accepted ruling; only 1 story hit slice-contract since 11-26 (ops.db events) | S | 40 -> SLICE-CONTRACT-CARRY |
| #291 configure diff on the gate host; trend per mode | DONE | configure diff runs on class skylake-sp (`tools/snapshot/steps.toml:470`) while the CI gate is on mei (`ci_host`); trend anchors are per class product/docs/other (`ops/trend.py:75`, #8914) | - | - |

## G7 pipeline items

| item | class | evidence | size | prio |
|---|---|---|---|---|
| #9085 tripwire/digest count costs as gains | OPEN | same `is_gain` as #32 | (in M) | 76 -> TRIPWIRE-HONEST-GAINS |
| 11-29 digest frame check grouped by series | OPEN | `tripwire.frame_check` (ops/notify.py:115) has no series grouping | (in M) | 76 -> TRIPWIRE-HONEST-GAINS |
| #9086 validate.py as a head-keyed job, admit on its verdict | OPEN | the dispatcher and ci.py do not mention validate.py; the snapshot agent still drives it | M | 62 -> SNAPSHOT-OPS |
| #9090 nightly wl_kits red | MOOT here | owned by the WL-KITS batch (WL-KITS-RED-CAUSES 8156131d6, WL-KITS-ONE-INPUT 0090dfc32, owner batch 6); alert 2274 stays open until a green nightly | - | - |
| #9091 trend alert texts name the recorded cause | OPEN | `ops/trend.py:211,237` still say "find the cause" (the context page shows both open alerts that way) | S | 62 -> SNAPSHOT-OPS (ops alert texts) |
| #9093 clippy msrv mismatch | OPEN | `clippy.toml:4` msrv 1.85 vs `Cargo.toml` rust-version 1.95.0; REPO-HOUSEKEEPING left it with a ruling (~34 hand edits in crates/rt start-up/allocator; WIP branch task/repo-housekeeping-msrv-wip) | M | 45 -> CLIPPY-MSRV-195 |
| #9094 / #9112(b) reserve release and A-series ids | OPEN | `ops reserve` series are COMPAT, SR, SAT, D-X only; there is no release command | S | 50 -> RESERVE-IDS |
| #9112(a) cdiff rerun on a signal | DONE | CDIFF-RERUN-ON-SIGNAL (0fac9c12c, merge ca6ed93a3) | - | - |
| 1202B-CDIFF keep differing out/*.tar | DONE | `tools/snapshot/steps.toml:481` keeps `{ram}/cdiff-{attempt}/differing.tar` | - | - |
| #9140 count medians move by 1 | DONE | COUNT-ENV-LENGTH (3c03c210b) | - | - |
| #9141 verdict cache newline | DONE | 8d3a45f78 | - | - |
| 12-03 handback-check snapshot head | DONE | `ops/dispatcher.py:482` (12-03 rule: the snapshot result line is not the head) | - | - |
| 12-03 orphaned fake jobrun from test_validate.py | OPEN | `tools/snapshot/test_validate.py:515-527`: the fake jobrun loops `until -e go`; if the test's tmp dir is removed before the loop sees `go`, it loops for ever (the 12-03 orphan) | S | 52 -> SNAPVAL-TEST-ORPHAN |
| owe #292 weekly_exhaustive yields; rows 42-58 rerun; hb_max_age_s:ci-B; GATE-COST-1206 watch | MOOT here | waiting owes or coordinator actions, not tooling to brief | - | - |

## Briefs (handoff/backlog-g1-triage/)

TRIPWIRE-HONEST-GAINS (76), ROLE-JOB-GUARDS (72), HOST-TOOL-VERSIONS (66), RELEASE-STEP-NEXTEST (64),
SNAPSHOT-OPS (62), PRODUCTS-ONE-BINARY (62), CONT-RECHECK-AND-REMOVE-HOLDS (60), LAYOUT-BINS-VS-BASE (55),
SNAPVAL-TEST-ORPHAN (52), PRODUCTS-DIR-TARGET (50), LAB-COPY-TOOL (50), RESERVE-IDS (50), CLIPPY-MSRV-195 (45),
SLICE-CONTRACT-CARRY (40). The ops ones are Kind: ops, for whoever builds liella-ops. The coordinator may prefer to do
those itself, as the 12-08 file marked them "mine".

## Handoff

- Branch `task/backlog-g1-triage`, planning only: this file, 14 briefs under `handoff/backlog-g1-triage/`, the report
  `handoff/reports/BACKLOG-G1-TRIAGE.json`. No code, no liella-ops edits, no jobs.
- Not re-checked here, because they already have stories: #19 #35 #56 #61 #68 #76 #77 #91 #97 #109 #122 #128. #33 also
  already has a story (HOT-TEXT-COUNTS-ON-PASS, running), though the skip list does not name it.
- Not verified: alma, hayase and nijika (#36: host key refused from chisato); whether any tool shares a base source tree
  (#70, its brief decides first); the #9086 snapshot saving (its brief measures first).
- Next step (coordinator): update SPINUP-BACKLOG.md from the two tables, and submit the briefs in priority order. Do not
  redo the DONE/MOOT checks; each row names its evidence.
