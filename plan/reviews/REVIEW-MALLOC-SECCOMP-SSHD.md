# REVIEW-MALLOC-SECCOMP-SSHD: chain MALLOC-SECCOMP-SSHD (malloc under OpenSSH's preauth seccomp filter; Aqours alpha-1 blocker)

Reviewer run of 2026-12-01, started by the rabbit-hole tripwire (3 reds). Members: MALLOC-SECCOMP-SSHD, -2, -3 and -4.
-4 is still running. Sources: `ops log` for each member, the four briefs, the hand-off reports and notes on the
branches, the job rows (`jobs.tsv`) on both build hosts, `ops status`, `ops owes`, `ops digest`, and the code on
`task/malloc-seccomp-sshd-3`.

**Verdict: not a rabbit hole.** The defect was found, fixed and proven on Aqours' image in the first leg, about 2.5 h
after the report. The rest of the cost came from widening the fix and from friction in the pipeline. The chain was
not searching without results. **Recommendation: continue with named changes** (end of this document). Finish -4
short, prove the final code on the image again, land it, publish the blocker snapshot, and widen nothing more in this
chain.

## Timeline

| Leg | Agent time | What the code did | How it ended |
|---|---|---|---|
| 1 | 3 h 31 m | Found the cause: the filter's mmap flag mask answers `MAP_NORESERVE` with `EINVAL`, and it kills `mbind` and `prlimit64`. Fix: retry a refused mapping plain, then skip those calls. Filter test added; VM login proven on a copy of the image. | Red at the hand-back check: a train-owned decisions file was edited, and the start-up job was still running |
| 2 | 2 h 23 m | Widened under ruling #8968: dropped `mbind` (D-3.28); read `RLIMIT_AS` and the allowed nodes at start-up (D-3.27); the same retry for thread stacks and the name-service cache. DYN-START-RING bounds +1 (ruling #8983). | Red at the hand-back check: handed back PENDING JOBS while its jobs were running, and the role held an older head |
| 3 | 2 h 34 m | **No code change.** Waited for leg 2's jobs (the start-up job alone took 1 h 57 m) and fixed one plant. | COMPLETE and verified, then CI red: `startup_instr_c` 2314 against the limit 2155 |
| 4 | running | Attribute the +159, trim it, raise the row by the residual only | |

## Premise check

1. **Two of the three "measured gains" are costs.** The brief's gains are coverage 5 -> 6 plants caught (a gain),
   `runtime::start` text 5850 -> 6840 bytes (+990 B in start-up bin 0: a cost) and numa_place faults 74538 -> 74542
   (+4: a cost, or noise). `tripwire.is_gain` treats only `kind: cost` as a cost, and leg 2 filed these two under
   `size` and `faults`. Owe #32 has named this gap since 11-20 ("a regression or a size cost is not a gain (needs a
   direction in impact entries)"). This chain is a second instance, and here the brief printed a cost as the
   "largest" gain.
2. **The real gain cannot be seen.** Leg 1 recorded `correctness` (ssh logins on the image, measured) and `unblock`.
   Neither has numbers, so the tripwire counts nothing for them. A blocker's gain can be given numbers:
   "ssh logins accepted, boots: 0 of 6 -> 6 of 6".
3. **Two of the three reds are procedure, not product.** Red 1: an edited train-owned file, plus a job still
   running. Red 2: jobs still running, plus an unsynced head. Only red 3 is the product: a start-up instruction cost
   that was measured but never entered in `bench/instr_limits.tsv`.
4. **The cost figures are right, but they leave out the jobs.** 3 h 31 m + 2 h 23 m + 2 h 34 m = 8 h 28 m, so the
   brief's 8.5 h is correct. The brief does not count the 23 jobs (13.2 h of job wall time, 36.2 CPU-hours) or the
   CI train (36 min, 15.9 GB written).

## Cost against gain

| Job kind | Jobs | Wall time | Wasted (superseded or failed) |
|---|---|---|---|
| plants | 8 (for 6 plants) | 5.2 h | 4: one mutant folded away (no-mark); no-start-nodes refused twice by the start-up data check (WARN-NO-MSG); one rc 124; one rc 2 |
| start-up and other tests (§9: `cargo xtask test` with 7574 tests in 3749 s, then the full-profile `so` and `hot_text_products`) | 5 | 4.7 h | the first start-up job was killed at 1 h 56 m (rc 143) after leg 2 changed the code |
| gate | 4 | 3.1 h | 2 (the products build refused a heap section in `libm.a`; then the DYN-START-RING +1) |
| hand-back prechecks | 6 | 0.2 h | 4 red |

**Gain (measured, not yet landed):** OpenSSH's preauth filter no longer makes malloc fail. Leg 1's code was proven on
the image. The final code is proven by the oracle modes `sshd`, `sshd-first` and `sshd-threads` and by
`heap_meta_products::the_heap_grows_under_the_openssh_preauth_filter`. Under the flag-mask filter, `pthread_create`
now succeeds where it returned EAGAIN. 6 of 6 plants are caught. Delivered to Aqours so far: nothing. The blocker was
reported at about 17:10Z on 11-30 and is still open.

**Price that lands with it (measured):** two start-up system calls (`prlimit64`, `get_mempolicy`), user instructions
+185 for the static empty program (2613 -> 2798) and +159 for the dynamic C start-up (CI: 2314), and +990 B of
`runtime::start`. A program that allocates made both calls before, at its first allocation, so for it the calls move
and are not added. The ratchet holds for real workloads. Only programs that never allocate pay the full price.

## Premises that look false

- **-4's "Why it keeps going red" blames the third red on one omission.** It says: "a cost that had been measured, but
  its limit row was never moved". That is only part of it:
  - The flow sends instruction limits to CI (developer-flow reference §8: "all rc 0 -> CI (whose instruction-limit
    check gates the counts)").
  - The standing rule forbids loosening a bound without a ruling, and #8983 covered only the system-call bounds.
  - Leg 2 reported the +185 in its hand-back. The coordinator then verified the jobs and queued CI without checking
    the number against the row. The row's headroom was 80 instructions (2075 measured against a limit of 2155).

  So the miss is a gap in the process, shared between the agent and the coordinator, not one agent's slip.
- **-4 cannot do step 3 on its own host.** Its brief (`Host: -`) asks for measurements and a rerun on the EPYC 7551 build host.
  The dispatcher admitted it to the Xeon build host. The only `startup_instr_c` row is keyed `AMD EPYC 7551`, so the
  run can neither reproduce nor verify the red there. Flagged as #9004.
- **The original brief's blocking proof does not hold for the final code.** That proof is "ssh logins work on a copy
  of Yohane's image with the fixed library installed". It was met by leg 1's code (3ba67b622), but the code that
  lands is leg 2's (c95486987), which is a different design. -3's report says the VM proof was not run again, and
  COMPLETE was accepted without it. Flagged as #9003.

## Processes due for a rethink

1. **Scope of a blocker (ruling).** Leg 1 had a fix proven on the image about 2.5 h after the report. Ruling #8968
   widened it in the middle of a leg, and on merit the wider design is the better one. Leg 1 switched modes on the
   first `EINVAL`, so it would not have saved two cases: a process whose first allocation comes after the filter,
   and a host with two or more nodes, where `mbind` is killed before any mapping is refused. But the widening is what
   brought the start-up cost, red 3 and two of the three extra legs, and Aqours has waited about 10 h so far.
   Proposed rule: a release blocker lands its smallest proven fix first, and the snapshot goes out with it. The
   general fix follows as a stacked story under the usual gates.
2. **The hand-back check turns PENDING JOBS red (ruling: owe #297, deferred by the owner to after spin-up).** When the
   only reds are "queued or running", the story goes red, and the next leg is an agent paid to wait. Leg 3 took
   2 h 34 m with no change to the code. Blocker stories under the freeze are exactly the stories that hit this,
   because §9's start-up job takes about 2 h. Bring #297 forward. If it stays deferred, use a manual stop-gap: in
   that case the coordinator runs `ops handback-check` again after the named jobs end, instead of drafting a
   continuation.
3. **§9 runs 2 h of start-up checks but leaves out the start-up instruction limit.** That limit is the check that
   went red, and it is cheap to run on its own. Add it to §9: a change to start-up code also runs the
   `cbench_startup` rows of `bench/instr_limits.tsv` on the CPU those rows are keyed to (`cargo xtask bench
   --compare --counters`). Have precheck compare the report's start-up `cost` entries against those rows.
4. **A plant that does not build costs a whole plants run.** Here that was 25 to 77 minutes each, and 4 of the 8
   plants jobs were reruns. A mutant that fails to build, or that the compiler folds away, should be reported in
   minutes, before the baseline run.
5. **Direction of impact entries (owe #32).** This chain is a second instance (see the premise check above). Until
   #32 lands, briefs that cite tripwire gains should print the sign of each change.

## Design note for after the freeze (not this chain)

The two start-up reads answer two questions. `RLIMIT_AS` sizes the registries (T14, Yohane #21 `ulimit -v`). "More
than one allowed node?" turns on sharding by node. Both might be answered without any call a sandbox kills:

- **The limit, by trying.** Make the first reservation at full size. On `ENOMEM`, the refusal an address-space limit
  gives, halve it and try again. `recheck_limit` already tries again later.
- **The topology, from the node the vDSO's getcpu reports** (`node_hint`, which `shard()` already uses). Turn
  sharding on the first time a thread reports a node other than 0. Blocks already go back to their owner shard
  from any thread, and the filter test already moves a thread between nodes.

Not measured yet: the cost of the refused mappings under a limit, and a cpuset whose allowed memory nodes differ
from its CPUs' nodes. If both hold up, every program that allocates saves two system calls compared with both
before and after this chain, and nothing is read at start-up. This belongs in the owner's "restricted environments"
line, with #8984 (`pthread_create`'s `RLIMIT_STACK` and `uname`). Measure it before designing it.

## Recommendation

**Continue with named changes:**

1. -4 finishes as briefed (attribute the cost, trim it, raise the row by the measured residual only) on the EPYC
   7551 host, or with the train's ci-instr named as its check (#9004).
2. Before the blocker snapshot: one ssh login on a copy of the image with -4's final head (#9003).
3. Widen nothing more in this chain. #8984 and the design note above go to the restricted-environments line after
   spin-up.
4. Process: items 1 and 2 are rulings; item 3 goes into §9 and precheck; item 5 goes to owe #32.
