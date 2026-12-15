# REVIEW-TRUST-MSEAL: independent review of chain TRUST-MSEAL

Trigger: rabbit-hole tripwire, 2026-12-15T13:44Z ("8 legs >= 8; 4 runs, 3 continuations, 2 reds, $17.22,
7.6 agent-h; no measured gain in runs.impact"). Members: TRUST-MSEAL, -2, -3, -4 (-4 running at review time).
Sources: the members' briefs, `ops log`, `runs` rows (read-only), the hand-off reports on `task/trust-mseal-3`,
`docs/plans/TRUSTED-FILES-THREAT-MODEL.md` and `crates/core/src/system.rs` on next, read-only probes of
kernel version and seccomp state on two lab machines.

**Verdict: continue with a named change.** Finish -4's shared seccomp-check speed-up and land it as a gain of its
own. Do not land the sealing code until its sealed path runs on a 6.10+ kernel without a filter in our own gate. If
no such host is available by the wind-down, park the sealing half (branch kept, no more legs).

## 1. The tripwire's numbers, checked

| Tripwire says | Data | Finding |
|---|---|---|
| 4 runs, 8 legs | runs 1 to 3 have 4 + 1 + 2 = 7 legs. Run 4 was admitted at 13:43:59Z, 31 s before the tripwire fired at 13:44:30Z | The 8th leg had done no work. It was the leg the owner directed at 12:38Z ("make the check cheap, then Aqours measures on a Yohane image"). The tripwire asked for an owner frame check about an hour after the owner had made one. |
| $17.22, 7.6 agent-h | 8.39 + 3.01 + 5.82 = 17.22. Run durations 2 h 56 m + 1 h 32 m + 3 h 08 m. Also 502 calls and 28.8 M tokens | Correct. All of it is runs 1 to 3. |
| 2 failure reds | run 1: `trust-mseal-test` rc 1. run 2: incomplete by design. run 3: `trust-mseal-3-gate4` rc 143 | **No red came from the chain's code.** Run 1's red was a fixture: base and head both refused a group-writable probe archive under umask 002 (#12795), and next has since fixed it (BUILD-MODES-NOT-UMASK). Run 3's red was the third gate in a row killed by SIGTERM during pass 2 with no failing test, with memory at the 16G cap (#12836, "sender not found"). That cause is still unexplained (see 3f). |
| no measured gain in runs.impact | `runs.impact` holds 8 rows, 5 of them measured: a cost of +14956 user instructions on `startup_instr_setloc` (6.8 kernel, 55549 -> 70505), its removal (54133 -> 54133), and the chain's own start-up code shrinking from 881 to 751 bytes | The wording is wrong but the conclusion holds. Impact was recorded, but none of it is a gain: the chain added a regression and then removed it. The security gain cannot be counted with counters, and it has never been exercised (section 2). |

## 2. Premises that look false

1. **The cost model in the original brief.** The brief says: "the first ENOSYS (or EPERM in a sandbox) turns sealing
   off ... at the cost of that one failed call". Run 1 proved this false (#12737). Under a seccomp filter whose action
   is kill, the process dies with SIGSYS on the first `mseal`. The design that replaced it (a procfs `Seccomp:` read,
   `prctl` and `mseal`) cost +14956 user instructions (+27%) per locale-loading process on 6.8. Run 3 then took the
   6.8 cost back to zero with a vDSO version gate. The threat model on next still states the old model: §3.4 says
   "Support is detected once per process: the first `ENOSYS` or `EPERM` turns sealing off", and contract C16 says
   "identical except for the one failed `mseal` per process". Both are stale (E7).
2. **The Premise line of -2, -3 and -4.** All three carry the original sentence: "open_trusted ... is the one place
   libniji maps a trusted system file, so sealing belongs there, once". Since 12-14 the coordinator note from RV19
   (#12475) and threat-model G2 forbid sealing in `open_trusted`. The scope is the accepted locale mappings only.
   The continuation generator appended "(to recheck on current next)" once per generation; -3 carries it twice per
   number. That marks numbers as stale, but nothing marks the premise itself as superseded.
3. **"A kernel of 6.10 or later exists in the lab (7.0), so the 'with mseal' half of the tests need not be skipped"**
   (threat model, G2). The only 7.0 machine is an LXC container under a seccomp filter (`Seccomp: 2`, one filter), with
   no perf, and its host key was refused from the build host (#12834). Every build and CI host checked runs 6.8 as a
   KVM guest. **As a result, no lab machine has ever run the sealed path:** seal succeeds, then `mprotect` and
   `munmap` fail with EPERM; the second half of the late-filter test; behaviour across fork and exec; and the X7
   probe that the threat model requires "on a 6.10+ kernel before landing". The gate is green only on the skip path.
   If this lands as it stands, the first time sealing runs would be in every Yohane process that loads a locale
   (Yohane ships 6.12).
4. **"Size: S"** was never revised. Run 1 used 248 calls against a budget of 60 (extended to 90, then refreshed three
   times). Budgets grew 60 -> 90 -> 100 -> 100.

## 3. Processes due for a rethink

a. **The tripwire counts admitted legs, not worked legs, and does not know about owner rulings.** It fired on a leg
   31 s old, which the owner had directed an hour earlier (E8: a review the owner had already settled). Proposed
   change: count a leg once it has ended. If the chain's newest continuation cites an owner ruling newer than the last
   ended leg, have the alert cite that ruling instead of asking for a frame check. Also fix the alert's wording:
   "impact recorded, no gain" is a different case from "nothing recorded".

b. **Continuation briefs inherit a premise that rulings have already overturned** (2.1 and 2.2). Proposed change: a
   continuation's Premise line should be the last ruling's restatement, or say plainly "superseded by #N". Also stop
   the repeated "(to recheck ...)" markers.

c. **Threat-model-first missed a hazard already handled in our own code.** The shared seccomp check in `aio` (on next)
   already deals with optional system calls under filters whose action is kill. The threat model still wrote "first
   ENOSYS or EPERM". Proposed change: the threat-model leg greps for existing handling of the same primitive (here,
   "an optional system call under a filter") and cites it.

d. **The lab has no kernel like the one users run.** Yohane runs 6.12; every build host runs 6.8. This chain's open
   question (the 6.10+ cost) and its remaining risks (sealed path, X7, fork and exec) all need a 6.10+ kernel without
   a filter. Today each one is a round trip through Aqours (E2: process built around a capability we lack). Proposed
   change: give one KVM build guest a 6.10+ kernel (for example the distribution's newer kernel line), or add a small
   dedicated guest. Gate jobs that need it would run there. That takes root, so it is a ruling.

e. **The measurement kit planned in -4 (owe #703/#708) would understate the cost:**
   - It counts `instructions:u` and falls back to wall time. The check's main cost is probably in the kernel:
     `openat`, `fstatfs`, several `read`s while `/proc/thread-self/status` is generated, `close`, then `prctl` and
     `mseal` (which splits a VMA). User counts miss all of that, and wall time alone is not accepted as evidence.
     Count `:u` and `:k` separately, plus system calls (`strace -c`).
   - It loads "1, 2 and 3 locale files". A category-file locale such as the distribution's C.UTF-8 has 12 category
     files, and `setlocale(LC_ALL, "")` resolves each category separately. One check per newly mapped file could
     therefore run up to 12 times per process. Not verified on libniji; the kit should measure that case.
   - No decision rule was stated before measuring (principle 3). The owner "decides on the measured number", but no
     bar exists yet.

f. **Unexplained gate kills.** Gates 2, 3 and 4 of run 3 all ended with rc 143 during pass 2, with no failing test,
   memory at the 16G cap, and an unknown sender. The -4 brief files this as "a killed gate", unrelated. Under the
   no-flakes rule it is a pipeline defect (E1) that needs an owner. It cost three gate runs and one red.

g. **Stacking on a base that keeps changing.** TRUST-MSEAL's `stacked_on` was re-pointed 9 times across
   LOCALE-FILES-TRUST-2 to -9. The release-layout red (WINDOW-BIN-BYTES locale 3 > 2) came from the base, not from
   sealing (#12835). The 12:38Z decision ("continues after LOCALE-FILES-TRUST lands, same files") is the right rule.
   It should be the default for a story that changes the same files as its base.

## 4. Cost vs gain

- **Chain:** 3 runs that did work (a 4th was just admitted), 7 legs, 502 calls, 28.8 M tokens, $17.22, 7.6 agent-h.
  3 reds, none from the chain's own code.
- **Gain: none measured.** On 6.8 the result is neutral: a regression was added and then removed. The security gain
  is real but small. In the threat model's own words, sealing "closes nothing in the file threat"; its value is
  exploit hardening of read-only data that the parsers already bound. It has not yet been exercised on any kernel.
- **Cost on 6.10+: unknown.** The ~15k user instructions per newly mapped file is an estimate. The kernel part has not
  been measured at all.
- **Theme:** trusted-files work is the costliest theme of the last 24 h (LOCALE-FILES-TRUST 14.9 agent-h with 6 reds,
  plus this chain's 7.6, neither with a measured gain).
- **A gain that can be measured is sitting inside -4.** `system::seccomp_mode` on next scans `/proc/thread-self/status`
  with a byte-by-byte state machine (`StatusField::feed`, 512-byte reads, and the `Seccomp:` line is about 1.4 KB in).
  `aio` and `trust_report` already pay that cost today, on 6.8. A line-at-a-time scan with one read is a gain we can
  measure in-house, on rows that already exist, whatever is decided about sealing.

## 5. Recommendation

Continue -4 with these changes (the coordinator decides; the first two need the owner):

1. Split -4's work. Land the faster shared `seccomp_mode` scan on its own, with measured user and kernel counts on the
   aio and trust_report rows on 6.8. That gives the chain its first recorded gain.
2. Do not land sealing until its sealed path, the late-filter test, behaviour across fork and exec, and the X7 probe
   run on a 6.10+ kernel without a filter in our own gate (3d). If no such host exists by the wind-down, park the
   sealing half with the branch kept, and stop adding legs.
3. Before Aqours runs the kit, fix the kit (3e: count `:u` and `:k`, count system calls, measure a 12-category locale)
   and write down the bar. A suggested rule: sealing stays on only if it adds at most N instructions (user + kernel)
   per `setlocale(LC_ALL, "")`, with N set by the owner. Otherwise seal only the archive, or turn sealing off.
4. Check for a filter once per `setlocale` call and seal the accepted files together, not once per newly mapped file.
   A thread that installs a synchronised filter can slip in between any check and the `mseal`, so checking per file
   is no safer than checking per call, and per call costs at most 1 check instead of up to 12. This is the
   coordinator's call; it does not change the owner's rule (skip under a filter, report once, ENOSYS silent).
5. When the sealing code lands, update the threat model's §3.4, C16 and G2 to match (2.1, 2.3).
