# HEADERS-LSEEK-AND-SYSCALL-NAMES: handoff

Branch task/headers-lseek-and-syscall-names (head: see `git log -1`). Role mei:~/w/s1. Scratch probes: mei:~/work/HEADERS-LSEEK-AND-SYSCALL-NAMES/
(p.sh = L_ probe, probe.sh = all probes, k612/ = Debian linux-libc-dev 6.12.117 extracted, k612/uapi = NIJI_UAPI dir).

## Decisions in force
- Coordinator answer to #9250: one group guard keyed on L_SET, each header keeps its own (reference) text; samedef rows
  L_SET/L_INCR/L_XTND moved defect -> reference (not dropped); no shared text. D-X.201.
- headers/macro-groups.tsv (key declared in spec/tools/table_keys.tsv) + Tables::macro_groups + Gen::macro_group.
- spec/abi/syscalls.tsv is a union (6.8 + 6.12: +uretprobe, +mseal); syscall_table.py merges, never drops.
- New check s09.d/40-kernel-names.py; s09.py P1 rows under `#ifdef __NR_<name>`.
- header_check.py: `--only` matching only a passing problems() module no longer reports "no unit selected".
- headers/dup-listed.tsv: L_INCR, L_XTND rows dropped (the DUP check asked for it).
- Differences row for SYS_uretprobe/SYS_mseal (no compat option, as the superset row); release note fragment.

## Evidence
- probe2: L_ probe 60 same, 0 DIFF (stock vs libniji, C/C++); header_check host UAPI 0 failed of 319, 6.12 UAPI 0
  failed of 85; libniji with 6.12 UAPI preprocesses SYS_mseal 462, SYS_uretprobe 335 (C, C++); stock 2.39: undefined.
- gate1 (170a22682) red: DUP rows + static (table-keys, lab-names): fixed. plants1: baseline of table-missing-name
  failed on the --only bug: fixed. plants2: 3 WARN-RC-ONLY (no msg:): msg: added. On 6038e3715: gate3 green (776
  tests), plants3 3 CAUGHT, static3 and clippy3 ok, precheck GREEN.

## Next step
None: handed back (JOBS: gate3, plants3, probe2). gate2 was stopped (stale tree).
