# HEADERS-SYSCALL-KERNEL-SUPERSET-ROW

Branch task/headers-syscall-kernel-superset-row. Code head 22db64e93 (docs only: one row in docs/differences-from-glibc.md, after the `<sys/vm86.h>` row).

Probe (compile and run, shiki; stock 2.39 with the host's 6.8 kernel headers, trixie libc6-dev 2.41-12+deb13u5 with linux-libc-dev 6.12.117):
- 2.39: SYS_statmount, SYS_listmount, SYS_lsm_get_self_attr, SYS_lsm_set_self_attr, SYS_lsm_list_modules all undefined.
- 2.41: 457, 458, 459, 460, 461.
- Full SYS_ comparison (all names, values): 2.39 vs libniji on the same 6.8 headers: only the five differ, no value differs. 2.41 vs libniji on 6.12 headers: libniji lacks SYS_mseal (462) and SYS_uretprobe (335); no value differs.

Decisions: no compat option, reason in the row. Nothing changed in headers (brief).
Open: libniji's SYS_ list lacks mseal and uretprobe (generated header, libc-include/sys/syscall.h), so "every __NR_ name" is not yet true; the row claims only the five.
Next step: none; hand back.
