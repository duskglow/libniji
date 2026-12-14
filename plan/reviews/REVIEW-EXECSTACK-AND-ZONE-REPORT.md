# REVIEW-EXECSTACK-AND-ZONE-REPORT: is the EXECSTACK-AND-ZONE-REPORT chain a rabbit hole?

Independent review, 2026-12-14, triggered by the rabbit-hole tripwire (5 stories >= 5). No code changes.

**Verdict: not a rabbit hole. Continue with named changes.** Each of the four reds has a different cause, and
none of them repeats. Two of them were the pipeline doing its job: a design gap was found before landing, and a
security test whose coverage had been cut was caught in code review. The chain's real costs are elsewhere: one
over-long first run (71% of the money), and a promised cost proof that was never measured. Both sit on the
remaining step.

## 1. Premise check

The tripwire's numbers are right. From the `runs` table:

| run | model | legs | calls | cost | wall | result | red cause |
|---|---|---|---|---|---|---|---|
| -1 | sonnet | 4 (3 refreshes + 1 extension) | 233 | $3.47 | 3.35 h | PENDING JOBS (work done, gate and plants green) | refused: a pattern kill (process rule) |
| -2 | sonnet | 1 | 40 | $0.45 | 1.35 h | INCOMPLETE, ruling #12447 | real design gap: in a user namespace, host zone files show as the overflow uid, so the owner rule gave UTC under `unshare -r` and in rootless containers |
| -3 | sonnet | 1 | 40 | $0.51 | 0.77 h | COMPLETE | code review: to stay green on a non-root gate, the secure-mode TZ confinement test (s23_6_c_2) had been weakened without being raised |
| -4 | sonnet | 1 | 30 | $0.48 | 0.69 h | COMPLETE, review APPROVE | CI release step: `rust-dylib` cannot find `niji_trust` |
| total | | 7 | 343 | $4.90 | 6.2 h | | |

The headline is still misleading in two ways:

- **"No measured gain" holds by construction, not because of what the chain did.** `ops/tripwire.py::is_gain`
  counts only `perf`/`faults`/`size` (lower is better) and `accuracy`/`coverage` (higher is better), and only with
  numeric before and after values. This chain is security and correctness work (TF-6 of TRUSTED-FILES-DESIGN). Every
  report records `correctness` or `coverage` impact without numbers, so the tripwire can never see a gain here. Any
  trust-boundary chain that reaches 5 stories will trip with "no measured gain", however it is going.
- **The trigger was story count alone.** $4.90 is a quarter of the $20 threshold, and 7 legs is under the 8-leg
  threshold. Runs -2 to -4 were cheap single-leg continuations ($0.45 to $0.51 each). The fifth "story" (-5) was
  submitted at 11:42:15Z, and the tripwire fired 5 s later. It has not run.

## 2. Cost vs gain

- **Gain (estimated, not measured; nothing has landed):**
  - the TF-6 behaviour: an ignored zone file gives UTC plus one niji-trust record, and the execstack allowlist reports
    an ignored fragment or directory;
  - the pure trust policy moved into its own crate (`niji-trust`), so core does not depend on the loader;
  - a user-namespace regression found and fixed before it could reach a distribution's rootless containers;
  - the secure TZ confinement proof restored on an ordinary-user gate, with plants caught.
- **Cost:** $4.90 and about 6.2 agent-hours. Run -1 accounts for $3.47 (71%), 233 calls and 4 legs. That is S-story
  scope that turned into a design leg mid-run: the crate split was decided after the gate showed that a `core ->
  niji-ld` edge pulls niji-math into loader changes.
- **The cost bar the brief set has never been met.** The original brief says: "None measurable (no added system
  call); show the tzset row unchanged." Across four runs:
  - -1 did not measure it (#12442).
  - -2 measured the head only, with no before figure (#12449: mktime_new_york 766 instr/op).
  - -3 and -4 did not measure it.
  - Code review R1 note 2 found extra system calls on the refusal path: openat/read/close of
    /proc/sys/kernel/overflowuid before `getuid`. That path includes the supported `TZ=:file` owned by the real user.
  - R2 (#12473) found the first-`localtime_r` page-fault probe at 1259 against a bound of 1162 on this chain's gate,
    printed as WARN rather than failing. The same WARN appears in TRUST-REPORT-2/3/5/6 logs. Nobody has compared it
    against next.
  - The -5 brief no longer restates the bar. Its "The change" points at the -4 brief, which is itself a
    continuation.

## 3. Premises that look false

1. **"Cost: None measurable (no added system call)"** (EXECSTACK-AND-ZONE-REPORT brief, "## Cost"). The -4 head
   contradicts it. In `crates/core/src/time.rs::read_open`, an owner refusal calls `unmapped_owner()`, which reads
   /proc, before the real-uid verdict. That costs three system calls on the `TZ=:file` path. The common path
   (`/etc/localtime` owned by root) does stay at zero added calls. TRUST-OVERFLOW-OWNER-RANGE item 1 ("the common
   path gets no new read or system call") partly covers this. But it does not say that the real-uid verdict must run
   before any /proc read.
2. **The tripwire's "no measured gain"** (section 1) is true of every correctness/security chain by design. It
   should not be read as evidence about this chain.
3. **The -5 brief's Premise line** carries "(to recheck on current next)" four times after each number, and the
   marks land on section numbers ("section 8", "Design section: 2", "F3/F8, 5"), not on measurements.
   `tools/draft_continuation.py`'s marker is not idempotent: each continuation marks the already-marked text again.

## 4. Findings not routed (E5)

#12472 lists the R1 notes the -4 run left alone "by instruction". It covers notes 1 to 4, 6 and 7, but **R1 note 5
is missing**. On the -4 head, every `Verdict::Ignored` in `read_open` sends a LOG_AUTHPRIV|LOG_CRIT report. That
includes non-regular targets (`TZ=America`, a directory; `TZ=:/dev/null`, a device), which used to be a silent "no
zone". Ruling R4 set the facility and priority. It did not say that a non-regular file is a trust event. As it
stands, an ordinary TZ typo writes a critical entry to the security log. Also open:

- R2 note 3: no plant on the secure TZDIR / outside-path branch.
- R1 note 7 = R2 note 4, open for two rounds: the plant `zone-real-user-in-secure` targets a line that no longer
  exists, so rerunning the plants file would not apply it.
- #12473: a count over its bound only warns. Either that is a gate defect or the bound means something else. It
  touches E1 trust, not just this chain.

## 5. Processes due for a rethink

1. **The Rust dylib's crate graph is a second, unchecked copy of Cargo's.** `spec/abi/rust-abi.toml` (`[lr1.crates]`)
   lists the dylib's crates and their dependencies by hand. `cargo xtask rust-dylib` reads it, and only the CI
   release step runs it. The direct tier selects `rust-dylib` only for xtask/rust_dylib and native-example changes,
   and no static check compares the TOML against each crate's `Cargo.toml` path dependencies. So any new dependency
   of `niji`, `niji_rt`, `niji_mem`, `niji_math` or `niji_native` passes the direct gate, precheck and code review,
   and then fails the train (here: a 19-min train, 20.6 GB written). The ops db shows one occurrence so far, but crate
   splits are a standing technique (principle 5). Systemic fix: a `cargo xtask static` check that each `crates.<n>`
   dependency list equals that crate's workspace path dependencies, or generate the TOML from `cargo metadata`. It is
   cheap, it runs in precheck, and it makes this class of red impossible.
2. **The tripwire cannot tell convergence from a rabbit hole on correctness chains.** It groups red reasons by their
   first words, but it fires on story count even when every red has a different cause and cost per leg is falling
   ($3.47, then about $0.5 per run). A rabbit hole is the same cause coming back, or cost growing. This chain shows
   neither. Changing the trigger is the owner's call (#8157).
3. **Design made inside code legs.** The overflow-uid owner rule was decided inside -2/-3 (ruling #12447), was found
   unsafe for a mapped `nobody` in review (R1 note 1), and is now being redone by TRUST-OVERFLOW-OWNER-RANGE. This
   chain started (04:08Z) before the threat-model-first rule (owner, 12-14 ~02:20Z/05:30Z) could apply to it. That
   rule addresses the cause. Nothing further is needed beyond confirming that later trust stories follow it.
4. **Run -1's scope growth went unchallenged.** An S story ran 4 legs and 233 calls and created a workspace crate. A
   new crate is structure that is costly to unwind. -1 raised it as a ruling in its report, but only at hand-back.
   A challenge (`ops flag`) at the point of the decision would have been cheaper.

## 6. Recommendation

**Continue with named changes.** -5 is the last code leg of this chain:

1. Add `niji_trust` to `spec/abi/rust-abi.toml` (`crates.order` and the `niji` entry, plus any other crate that now
   uses it). Prove it by running `cargo xtask rust-dylib` as a named job, because the direct gate does not run it.
2. Measure the cost bar before and after against origin/next: the tzset/localtime/mktime rows (instructions and
   syscalls) and the first-`localtime_r` fault probe. That closes #12442/#12449/#12473 for this chain.
3. Fix the stale plant line (R1 n7 / R2 n4). It is a one-line change and keeps the plants file rerunnable.

Route to TRUST-OVERFLOW-OWNER-RANGE, which rewrites the same lines in `read_open`:

- R1 note 2: run the real-uid verdict before any /proc read;
- R1 note 5: report only trust reasons (owner, mode), not a non-regular target or a size limit;
- R2 note 3: add a plant on the secure TZDIR branch.

Close the chain when -5 lands. A sixth story should need a red with a new cause and a stated stake.

Separately, a small tooling story for the `rust-abi.toml` cross-check (section 5.1), and the idempotent recheck
marker (section 3.3).
