# TRUST-MSEAL handoff (after TRUST-MSEAL-3, leg 2)

Branch `task/trust-mseal-3` (continues `task/trust-mseal-2`; merged origin/next c43f65bf4, which is still next's
head). Sync with `--base origin/next` (the locale-files-trust chain and mseal are both not on next yet).

## What is in force

* Scope (threat model G2): only the locale archive and category files the trust verdict accepted are sealed
  (`Mapper::kept` -> `crate::trusted::seal_kept` -> cold `seal_now` -> cold `seal_checked`).
* vDSO version gate (#12793): `seal_now` reads the kernel version from the vDSO's `Linux` note on the first seal;
  below 6.10 (or no note) sealing is off for the process, silent, with no system call. From 6.10, `seal_checked`
  runs the seccomp check before every seal (only off is cached), reports a filter or `EPERM` once, and stays silent
  on `ENOSYS` (#12778). D-X.286.
* Leg 2: the seccomp check and `mseal` moved out of `seal_now` into `seal_checked`, so a pre-6.10 kernel never runs
  them and the trace-driven start-up layout no longer places them. Release hot group: `seal_now` 881 -> 751 bytes
  (bin 2, modes locale/tool); `seal_checked` not in the group.
* `layout/contracts.tsv` WINDOW-BIN-BYTES `windows-release` fork 2 -> 1 (the contract asked for it; it holds with
  and without sealing).

## Measured (keke, Linux 6.8, role n1)

* `trust-mseal-3-counts` (startup-pair, base = the same tree with `seal_kept` a no-op): setloc 54133/54133,
  printf 59051/59051, wctype 54615/54615, c 2099/2099 (fixed layout, judged: all ok). The previous run's
  +14956 per locale-loading process on 6.8 is gone. (Randomised layout, never judged: setloc +5 median, noise.)
* Release layout (`NIJI_FULL_PROFILE=1 cargo xtask so`): head `locale 3/2`, `tool 3/2` red; the no-seal base gives
  the same (`trust-mseal-3-layoutbase`); origin/next c43f65bf4 is green (`trust-mseal-3-layoutnext`: locale 2/2,
  fork 2/2). So the red comes from the stacked locale-files-trust chain (e.g. `trust_report::judge_file`, 1961
  bytes in bin 1 for locale/tool), not from sealing; LOCALE-FILES-TRUST-6/7's planner change is the expected fix.
  Logs: `~/work/trust-mseal-3/layout-rel{,-base,-head,-next}.log` on keke.
* gate2 (6974f2fe2) and gate3 (92b6ba060) both ended rc 143 (SIGTERM) with no test failure and no
  `gate: peak memory` line (the gate scope itself got the signal), at 8 and 35 min, both with memory at the 16G
  cap (mem_peak 17.19 GB, oom_kill not recorded). It is not jobrun's time cap (that records 124). Each time a
  queued counts job of this story took the freed slot 1-3 s later; that is a consequence, not shown to be the
  cause. Sender NOT found (journal: user scope only; `~/bin/shared`, `~/bin/queued/cargo` show no kill).
  gate4 (same head) is queued behind counts2 on the role's products lock: if it ends 143 too, the cause is in the
  host's gate/slot tooling; look at memory pressure handling at the 16G cap first.
* `trust-mseal-3-plants2` on 92b6ba060: 5 of 5 caught. `trust-mseal-3-counts2`: startup-pair on 92b6ba060 (copies
  of the role; base = seal_kept no-op), log `~/work/trust-mseal-3/pair2.log`.

## Not measured: the 6.10+ cost (RULING NEEDED)

chisato: `ssh -o BatchMode=yes chisato uname -r` answers "Host key verification failed", both from the agent
machine and from keke. Not worked around. Estimate from the 6.8 decomposition: about 15k user instructions per
newly mapped locale file (procfs `Seccomp:` scan, which dominates, + prctl + mseal), plus the kernel's cost of
generating `/proc/self/status` (unmeasured). The scan (`niji::system::StatusField`) reads one byte at a time, and
`Seccomp:` sits about 1.1 KB into the file. Options: (b) a line-at-a-time scan (memchr for newlines, a prefix
compare per line) shared with aio and trust_report, with no new risk; (a) `PR_GET_SECCOMP` alone (risk: a filter
that kills on prctl); (c) seal the archive only. Recommendation: (b), measured on a 6.10+ host, then (a) if it is
still over budget.

## Next step

Ruling on the 6.10+ cost and on chisato access; then implement (b) and measure setloc/printf/wctype base vs head on
a 6.10+ kernel.
