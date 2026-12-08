# HEADERS-LSEEK-AND-SYSCALL-NAMES: handoff

Branch task/headers-lseek-and-syscall-names (head: see `git log -1`). Role mei:~/w/s1. Scratch probes: mei:~/work/HEADERS-LSEEK-AND-SYSCALL-NAMES/
(p.sh = L_ probe, probe.sh = all probes, k612/ = Debian linux-libc-dev 6.12.117 extracted, k612/uapi = NIJI_UAPI dir).

## Decisions in force
- Coordinator answer to #9250: one group guard keyed on L_SET, each header keeps its own (reference) text; samedef rows
  L_SET/L_INCR/L_XTND moved defect -> reference (not dropped); no shared text. D-X.201.
- headers/macro-groups.tsv + Tables::macro_groups + Gen::macro_group (xtask/src/headers.rs).
- spec/abi/syscalls.tsv is a union (6.8 + 6.12: +uretprobe, +mseal); syscall_table.py merges, never drops.
- New check s09.d/40-kernel-names.py; s09.py P1 rows now under `#ifdef __NR_<name>` (else 6.8 hosts fail on uretprobe).

## Evidence so far (job headers-lseek-and-syscall-names-probe1, before the s09.py P1 fix)
- L_ probe: 60 same, 0 DIFF (stock vs libniji, C/C++).
- Stock 2.39 with 6.12 UAPI: SYS_mseal and SYS_uretprobe undefined (so libniji differs: needs a differences row).
- header_check with NIJI_UAPI=6.12: 0 failed of 85 (P1 asserts SYS_uretprobe == 335, SYS_mseal == 462).
- header_check host UAPI: 39 P1 failures on SYS_uretprobe -> fixed by the s09.py `#ifdef __NR_` change (rerun to confirm).

## Exact next step
1. Rerun probe.sh as a new job (label headers-lseek-and-syscall-names-probe2): expect header_check host 0 failed.
2. Differences row (NOT written yet): SYS_ names of kernels newer than the 2.39 reference's list (uretprobe, mseal):
   defined whenever the kernel headers define __NR_; 2.39 leaves them undefined with 6.12 headers (probe1). No compat
   option (same reason as the superset row on origin/task/headers-syscall-kernel-superset-row). If
   DIFFERENCES-DOC-FRAGMENTS has landed, write a fragment under docs/differences.d/ instead of editing the document.
3. Check the plants (handoff/HEADERS-LSEEK-AND-SYSCALL-NAMES-plants.txt) and gate jobs started at the end of leg 1
   (labels headers-lseek-and-syscall-names-plants1, -gate1); fix and rerun if red.
4. clippy, static, precheck; release note if required; report json; hand back.
