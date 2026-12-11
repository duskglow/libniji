# NUMA-QUERY-LAZY: stopped by ruling (#11309), no code change

Branch `task/numa-query-lazy`. The head is this handoff commit, on top of a WIP commit and its revert. The net change
against `origin/next` is this note and the report only.

## What happened

- The brief asked to move `get_mempolicy(MPOL_F_MEMS_ALLOWED)` from process start to the heap's first slow path.
- Step 0 premise check: D-3.27 (MALLOC-SECCOMP-SSHD, ruling #8968) put that query at start-up on purpose. A program
  may install a seccomp filter after start-up that kills unlisted calls, and OpenSSH's preauth filter is one such
  filter. If the heap then made `get_mempolicy` on its first slow path, the process would be killed by SIGSYS.
  `heap_meta_products::the_heap_grows_under_the_openssh_preauth_filter` ("sshd-first": filter before the first
  allocation) covers this case.
- Flagged as #11309, with an alternative: ask lazily, and also ask in libniji's filter-installing entries
  (`prctl(PR_SET_SECCOMP, SECCOMP_MODE_FILTER)`, `syscall(SYS_seccomp | SYS_prctl, ...)`) before the filter goes in.
- Coordinator ruling (#11309): keep D-3.27 as it is. The alternative still kills a program that installs its filter
  by a raw system call before its first allocation, and a crash risk is not worth one system call. Under Docker the
  start-up call already fails harmlessly (EPERM is answered as one node, so results are unchanged). Stop with no
  code change and hand back DO NOT LAND.

## Decisions in force

- D-3.27 unchanged: `RLIMIT_AS` and the allowed nodes are read at start-up (`heap::read_at_start`).
- The sandbox tier already proves that the start-up calls under Docker's default profile are allowed or harmlessly
  refused (`sandbox_products::docker_default_profile`, with `get_mempolicy` in `docker-default.expected`). No new
  test was added, per the ruling.

## What not to redo

- The lazy query with a pre-filter hook was written and reverted (commit `ba202e334`, reverted by the next commit).
  It is kept only as a record. Do not land it without a new ruling that accepts the raw-syscall filter gap.
- Reserved id D-3.35 is unused (its record was reverted with the code).

## Open questions

None. If start-up calls under sandboxes come back, the cost to weigh is: one `get_mempolicy` per start (EPERM under
Docker, no result change) against a SIGSYS kill for a program that installs a raw-syscall filter before its first
allocation.

## Exact next step

None: close the story.
