# REVIEW-TRUST-REPORT: independent review of chain TRUST-REPORT

Trigger: rabbit-hole tripwire, 2026-12-13T03:12Z (5 stories, 4 continuations, 4 failure reds, $8.67, 10.5 agent-hours,
"no measured gain in runs.impact"). The chain is TF-2 of docs/plans/TRUSTED-FILES-DESIGN.md: the syslog report of an
Ignored trust verdict, deduplicated in-process and, for unprivileged processes, across processes by an empty `O_EXCL`
marker in `/dev/shm` (owner ruling R5). Reviewed at TRUST-REPORT-5 head a77077b11 (run live, hand-back pending).

**Verdict: not a rabbit hole in cost terms, but in danger of becoming one. Continue, with a named change:** land
TRUST-REPORT-5 after its round-4 code review, judged against a written threat list and a stated stake (below), with
the next step decided in advance. No new design story now.

## 1. The premise checked

| tripwire claim | what the records show | finding |
|---|---|---|
| 5 runs, 10.5 agent-hours, $8.67 | runs table: 1.92 + 3.28 + 3.12 + 0.55 + 1.66 (live) h; cost 1.68 + 2.22 + 2.99 + 1.78 = $8.67 | correct |
| 4 failure reds | TRUST-REPORT: gate2 rc=1, which LOG.md (12-12 ~17:20Z) records as the s03 flake, not this chain's code. TRUST-REPORT-2, -3, -4: code review CHANGES (rounds 1, 2, 3; rounds 2 and 3 at the cap) | **3 work reds and 1 pipeline flake.** The tripwire counts the flake as the chain's failure |
| no measured gain | `ops/tripwire.py` counts only numeric `measured` entries of kinds perf, faults, size (lower) and accuracy, coverage (higher), and skips every superseded member's entries. The runs recorded `correctness` entries (never counted, by design) and coverage 0 -> 2 plants (TRUST-REPORT-4, dropped because it was continued) | **Structural, not evidence.** A security or correctness chain can never show a gain before it lands. The real gain is also zero so far, because nothing has landed |

So the cost numbers are right. The red count includes one flake, and the "no gain" line would read the same for a
chain that was going well. The signal that matters is the next one.

## 2. What actually drove the cost

All three work reds share one cause. Each was a new way for another user to reach the `/dev/shm` marker path:

1. Round 1 (TRUST-REPORT-2): a hard-link squat silenced the record, and the symlink case had no test. There were also
   two duplicates of existing primitives (`core::net::Text`, the log sockaddr), since fixed.
2. Round 2 (TRUST-REPORT-3): a flood of `/dev/log` made the send Dropped, and the marker kept the version silent until
   reboot. The coordinator's own rulings #12083 and #12084 came in at hand-back.
3. Round 3 (TRUST-REPORT-4): the round-2 fix (unlink on Dropped) opened a race. With `fs.protected_hardlinks=0` (not
   the default), a hard link made before the unlink leaves a one-link victim marker at a name the attacker chose.
   Ruling #12135 (the in-process slot) also came in at hand-back.

TRUST-REPORT-5's brief already names the pattern ("Every fix patched the attack named by the last review"). It changes
the design rather than patching again: the marker is made only after a sent record and is never unlinked. Its diff
against next is 804 lines of code and tests across 12 files. This is the right move. It also follows principle 5
(systemic first), but it came after three local patches.

## 3. Premises that look false or unstated

* **The stake was never written down.** Design section 5 says the marker is a *rate limit*. "Ignored" means the reader
  carries on as if the file were absent, whether or not a record is sent. Secure processes write no marker, and
  other users' processes keep their own markers. So "another user silences the record" means: one user's processes
  lose a duplicate-suppressed log line about a file that was already refused. That is real (it hides evidence), but
  it is not a trust bypass. Rounds 2 and 3 treated each such path as blocking. Round 3's path also needs a sysctl
  that is not the default. The thread rule asks for verification that is "proportionate, never expensive". With no
  stake on paper, nobody could apply that rule, so the review cap passed to the coordinator three times.
* **The threat list came after the code.** The design gives the marker's adversary one sentence (the squat). The full
  list of ways another user can touch the marker path was first asked for in TRUST-REPORT-4 and -5, after three
  rounds.
* **R5 "with a size bound and cleanup".** As built, each name is bounded but the number of markers is not. Cleanup
  happens only when tmpfs clears at boot (TRUST-REPORT's report, TRUST-REPORT-5's module doc). This may be what the
  owner meant, but no record shows that it was confirmed.

## 4. A residual TRUST-REPORT-5 does not remove

Never unlinking closes every window that libniji itself opens. But markers live in a directory shared by all users.
Another party can still remove one of the victim's names: the user's own cleanup, or session-end removal of a user's
shared-memory files. Together with a hard link made beforehand (again only with `protected_hardlinks=0`), that can
still leave a one-link marker at a name the attacker chose. This review does not test or rank the case. Its class is
"another user can name or link the victim's markers", and only a change of directory removes that class. A per-user
directory (for example `niji-trust-<euid>/`, mode 0700, owner checked when opened `O_DIRECTORY|O_NOFOLLOW`) does it:
`link(2)` and `rename(2)` both need access to the directory that is not there. A directory squatted by another user
fails the owner check, and the process falls back to "no marker, report", which gives more records and never fewer.

## 5. Processes due for a rethink

* **The tripwire's gain test does not fit security work** (E4). Report `gain: n/a (correctness only)` for chains whose
  entries are all correctness. Also count reds that match a `ci_known_flakes` entry (the #11864 duty) as not failure
  reds, the same way `NOT_FAILURE_REDS` already treats CI conflicts.
* **Trust-boundary stories: threat list and stake before code** (E3, E8). Any story that writes or trusts a file
  other users can reach should start from an enumerated list, in the design or the first brief: each way another
  user can act on the path, each with a test or a reason, plus what is lost if the attack succeeds. Code review then
  judges against that list. A finding outside it is first a question about the list, not a new continuation.
* **Scope added at hand-back.** In two of the three rounds a coordinator ruling arrived as a hold at hand-back, on top
  of the reviewer's findings. Raising them in the first brief or mid-run would have saved a leg each.
* **Gate cost dominates the hours.** TRUST-REPORT-2's direct gate took 93 min for 24 suites, because the branch touches
  niji, niji-boundary and niji-ld (#11908): 93 of the run's 197 minutes. That cost belongs to the open
  E1 trend alert, not to this chain's design.

## 6. Cost vs gain

5 runs, 7 legs, $8.67, 10.5 agent-hours, 4 review rounds (counting the coming round 4). The measured gain so far is
none landed. Estimated gain on landing: three real ways another user could silence the record are closed (hard-link
squat, flood with a kept marker, flood with a kept in-process slot); two duplicated primitives are removed; 8 plants
cover the new marker order. TF-3 to TF-6 (LOADER-FILES-TRUST, LOCALE-FILES-TRUST, EXECSTACK-AND-ZONE-REPORT) stack on
this chain. They are held by the quota pause until 23:00Z anyway, so the chain costs them nothing before then.

## 7. Recommendation

Continue, with these changes:

1. The round-4 review of TRUST-REPORT-5 judges against its hand-back's threat list and the stake in section 3. Record
   the section-4 residual (needs `protected_hardlinks=0` and an outside removal) in D-X.271 as accepted, or close it
   by the rule in item 2. The owner rules on which (see the hand-back).
2. Decision rule, set now: if round 4 finds another blocker of the class "another user can name or link this user's
   markers", the continuation moves markers into a per-user 0700 directory (section 4) and patches nothing else. If it
   finds nothing in that class, TRUST-REPORT-5 lands.
3. No further continuation in this chain without a measured or stated stake. A sixth story needs the owner's frame
   check.
