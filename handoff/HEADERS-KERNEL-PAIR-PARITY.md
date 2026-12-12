# HEADERS-KERNEL-PAIR-PARITY

Branch task/headers-kernel-pair-parity (stacks on task/headers-alias-kernel-spelling-2, not landed). Code head
39c78d858. Role keke:~/w/n1.

## Done (item 1, per coordinator note on challenge #11930)
- #11917's premise is false: the reference's <sys/resource.h> with <linux/resource.h> fails in BOTH orders (keke:
  glibc 2.39-0ubuntu8.9, linux-libc-dev 6.8, gcc 13.3). No resource.h change. The matrix said "the reference ... no
  other error" because compile_unit ignored header errors whenever an assert also failed.
- form.error_sites (error_lines is now its wrapper): also counts header errors no note maps to the unit;
  alias_matrix.compile_unit counts them as "other error". selftest() guards the classifier (ALIAS-MATRIX-SELFTEST).
- UAPI-PAIR sweep (alias_matrix.pair_sweep; `alias_matrix.py pairs [--all] [--headers H]`): every libc header x
  kernel UAPI file that share a tag/enumerator/typedef (or macro vs declaration) from different files, preprocessed
  once in libniji's tree; compile-only, both orders; libniji first, the reference only where libniji fails. Default:
  names libniji's own text defines (13692 units); --all also names reached through kernel includes (14392).
- Found 86 libniji-only breaks, fixed: (A) struct timespec vs <linux/time.h>/<linux/timex.h> in ~14 headers:
  headers/kernel-guards.tsv + aggregates.rs wrap the tag in `#ifndef _STRUCT_TIMESPEC / #define _STRUCT_TIMESPEC 1`
  inside the emit-once guard (probed: the reference defines it and skips the struct when it is predefined). (C)
  <sys/sysinfo.h> includes <linux/kernel.h> and owns struct:sysinfo (probed: the reference defines both kernel guards).
  D-X.263.
- Not fixed, reported (REPORTED / OTHER_ABI in alias_matrix.py): (B) <asm-generic/posix_types.h> first, then sched.h,
  pthread.h, spawn.h, thread_db.h (via sched.h's <linux/sched/types.h> for sched_attr, the 2.41 interface, owner
  ruling R3) and sys/kd.h (<linux/kd.h>). Other-ABI kernel headers (*_32.h, *_x32.h, int-l64.h) are skipped.

## Not done (item 2): the reported alias classes, 76 cells in default scope (80 before)
Each needs macro-spellings.tsv rows found with `alias_matrix.py oracle`, then the class becomes gated automatically
(pairs with a spellings name fail):
- netinet/ip.h, netinet/ip_icmp.h (60 cells): IPTOS_CLASS_CS0..7, IPTOS_CLASS_MASK, IPTOS_LOWCOST, IPOPT_DEBMEAS:
  the reference warns on "Y as its value", so its text is not the decimal; oracle `netinet/ip.h:IPTOS_CLASS_CS0`.
- link.h (6): DLFO_EH_SEGMENT_TYPE: reference text is token-identical to `PT_GNU_EH_FRAME` (no warning on "X as Y");
  PT_GNU_EH_FRAME itself is under #ifndef (guarded) in libniji.
- sys/resource.h (8 -> 4 after the error-flag fix): RUSAGE_THREAD is under #ifndef (kernel-spelled); the reference
  redefines it outright (warns "RUSAGE_THREAD as RUSAGE_LWP"); likely spellings rows RUSAGE_THREAD and RUSAGE_LWP
  (oracle `sys/resource.h:RUSAGE_THREAD:RUSAGE_THREAD`). The RLIM_* cells are the shared round's error flag.
- 21 kernel-spelled names under #ifndef warn less (NOTE line): each needs a spellings row to be defined outright.

## Cost
alias-matrix header check: ~15 s -> ~68 s on keke (the sweep ~50 s). Tried and dropped: group units per libc header
(no gain: the kernel headers conflict among themselves, so groups fall back to pairs). Next idea: cache per-pair
verdicts keyed on the two headers' preprocessed hashes, or restrict the default to kernel-guards.tsv tags.

## Jobs (keke, started on code head 39c78d858; the role holds that tree, commits after it touch handoff/ only)
gate headers-kernel-pair-parity-gate, plants headers-kernel-pair-parity-plants (3 rows in
handoff/HEADERS-KERNEL-PAIR-PARITY-plants.txt, dir /dev/shm/claude/HEADERS-KERNEL-PAIR-PARITY/plants-1). Both were
still running at the refresh: `~/bin/jobwait` them first; fix anything red before item 2.

## Next step
1. jobwait the two jobs above. 2. Item 2 class by class from the list above (start with the oracle for the IPTOS
names: `python3 spec/tools/header_checks/alias_matrix.py oracle netinet/ip.h:IPTOS_CLASS_CS0` on the role), adding
macro-spellings.tsv rows, headers-gen, rerun the matrix; one plant per class (revert one row). Then a new gate and
plants on the final head, and the hand-back.
