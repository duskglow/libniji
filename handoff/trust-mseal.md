# TRUST-MSEAL handoff (after TRUST-MSEAL-4, leg 2)

Two branches, both merged with origin/next 39c94d117:

* `task/trust-mseal-4-scan` (head d527aee9f: 5c0e8c4eb + the merge): the faster shared `Seccomp:` scan
  (`niji::system::StatusField::feed`, one 2 KiB read). Landable alone. Gate **trust-mseal-4-scan-gate rc 0** (keke).
  Plants: the same commit is in the sealing branch; trust-mseal-4-plants3 covers it.
* `task/trust-mseal-4` (sealing): head ae4b2edea + this handoff. Gate trust-mseal-4-gate5 rc 0, plants trust-mseal-4-plants3 7 of 7 caught (keke). Does NOT land until the owner rules on the items
  below (6.10+ cost from Aqours' kit run, release tool window).

## In force on the sealing branch

* vDSO version gate (D-X.286): below 6.10 nothing is asked or called; only-off cache; filter/EPERM reported once;
  ENOSYS silent; the filter check once per locale call (`Files::unfiltered`).
* `vdso::linux_version` is lean now (cf4b4b78e): trusts its caller's `image_len` header check, walks the PT_NOTE
  segment as a slice, compares the name as two integers. Plants vnote-* in handoff/TRUST-MSEAL-4-plants.txt.
* layout/contracts.tsv equals next's again (fork release budget 2: next and this branch both count 2).

## Measured (keke, Linux 6.8, en_US.UTF-8 = the locale archive, 1 file; setarch -R, perf mean of 200; job
trust-mseal-4-v3, on the tree of 71d22f0c2 = ae4b2edea minus a line wrap; logs ~/work/trust-mseal-4/ on keke)

| what (user instr per locale-loading process, on - off) | old | now |
|---|---|---|
| 6.8 path: the version read only (unforced) | +238 | +170 |
| check forced on, procfs status + prctl + ENOSYS mseal (job counts2, archive) | +15277 (byte scan) | +4390 |
| check forced on, PR_GET_SECCOMP alone + ENOSYS mseal (`--check prctl`) | | +241 |

* The procfs check also costs about +87k kernel instructions (instructions:k 849695 -> 936362) and 4 system calls
  (openat, fstatfs, read, close of /proc/thread-self/status) besides prctl and mseal; prctl-only adds 1 (prctl).
* startup-pair (counts2, before the lean read): setloc/printf/wctype +270 each; the lean read should be about
  +200 there (not re-run: one call left in the budget). +0 is not reachable with a per-process version read: the
  start-up rows map the archive through the trusted reader.
* valgrind gives its guest no vDSO: under callgrind the version gate reads no kernel and seals nothing (on vs off
  +18). The kit's callgrind step is gone for that reason.
* Release layout (NIJI_FULL_PROFILE=1): next = tool 2/2, fork 2/2; this branch = tool **3/2** (WINDOW-BIN-BYTES red),
  fork 2/2, locale 2/2. Cause: seal_now (751 bytes lean, 811 before; it runs in tool and locale modes for the
  version read) joins bin 2, which on next already holds 64604 bytes (over the 64512 a bin takes with head-room),
  so 10 tool members (5448 bytes: strtoul, textdomain, getenv, ...) move to bin 1. Any added locale-path byte does
  this; no size cut fixes it. `python3 -I ~/work/trust-mseal-4/bins.py BASE HEAD` (keke) prints the moves.

## Rulings needed (in the hand-back)

1. Seccomp check: PR_GET_SECCOMP alone (+241 user, 2 syscalls with mseal) instead of procfs first (+4390 user,
   +87k kernel, 6 syscalls). Risk of prctl alone: a filter that kills on prctl kills the process at its first
   locale load on 6.10+ (procfs first avoids asking it). Recommend prctl alone (the bar is 300).
2. The 6.8 version read: +170 user per locale-loading process (accept), or seal nothing until the owner wants it.
3. Release tool window 3 > 2: next's bin 2 is full; raise tool's release budget to 3, or a layout change that keeps
   one-time members out of full bins (layout owner).

## Kit command for Aqours (Yohane 6.12, unfiltered; `$SRC` = libniji tree at task/trust-mseal-4's head)

    sh "$SRC/validation/mseal-kit/run.sh" --runs 1000 "$SRC" /var/tmp/mseal-kit 2>&1 | tee /var/tmp/mseal-kit.log
    sh "$SRC/validation/mseal-kit/run.sh" --check prctl --runs 1000 "$SRC" /var/tmp/mseal-kit-prctl 2>&1 |
      tee /var/tmp/mseal-kit-prctl.log

(`LOCALE=<name>` picks a locale libniji maps from files; a row that maps none stops the kit, exit 7. Lines: `BAR`,
`COUNT`, `VERDICT`, `SYSCALLS`.)

## Not to redo

The scan, the kit's zero-file guard, the version gate, the forced-check counts above, the next release baseline
(~/work/trust-mseal-4/nextrel on keke).

## Next step

1. Apply the owner's rulings 1-3. 3. Re-run startup-pair
(lean read) for the record. 4. Aqours runs the kit; the owner decides on its numbers.
