# TRUSTED-FILES-DESIGN handoff

Branch task/trusted-files-design; head: the commit that adds this note. Planning story: no code and no jobs.

**Output.** docs/plans/TRUSTED-FILES-DESIGN.md has the inventory (F1-F12), the first-principles threat argument,
measured options, the detection path, the build plan TF-1..TF-8 and the decision row D-X.253 (reserved, proposed).
There is one brief per code story in handoff/TRUSTED-FILES-DESIGN/*.md (TRUST-VERDICT, TRUST-REPORT,
LOADER-FILES-TRUST, LOADER-CACHE-SONAME, LOCALE-FILES-TRUST, EXECSTACK-AND-ZONE-REPORT, WRITERS-VERITY). The probes
and their raw output are in handoff/TRUSTED-FILES-DESIGN/probe/ (run.sh, soname.sh, verity.py, results.txt; run on
shiki sh3, kernel 6.8).

**Decisions in force (proposed, owner to rule).**
- One fstat on the opened descriptor plus a pure verdict. Trusted owners: root, the loader's owner, and the real
  user in a process that is not secure. Also `mode & 0o022 == 0`, which catches ACL grants through the mask. No path walk.
- Ignored means the reader behaves as if the file were absent. Report: one non-blocking datagram to /dev/log,
  skipped under seccomp, once per identity per process. Unprivileged processes also leave an O_EXCL marker in /dev/shm.
- The cache binding guard (DT_SONAME vs key) is evidenced on 977 shiki entries: 0 false positives.
- fs-verity is enabled by the writers only. mseal and PKU are not used (reasons in section 4).

**Premise corrections (flagged #11662).** The gconv modules list is not read (D-6.4). /etc/ld.so.preload was missing
from the premise and is the most important file, because it chooses code. The cache and preload readers have no fstat today.

**Open.** Rulings R1-R6 and questions Q1-Q2 in section 8 of the plan. Q2 is a user-namespace inode probe of the
reference's localedef/ldconfig (do they rewrite in place?), not run for lack of budget.

**Do not redo.** The cost table (section 1). The verity probe (the root ext4 on shiki lacks the verity feature:
ENOTSUP). mseal cannot be measured on 6.8 (ENOSYS).

**Next step.** Owner rules on D-X.253 and R2-R5. Then submit TRUST-VERDICT and TRUST-REPORT (TF-1, TF-2); the
rest follow in any order.
