# HEADERS-KERNEL-PAIR-PARITY

Branch task/headers-kernel-pair-parity (its stack base HEADERS-ALIAS-KERNEL-SPELLING-2 has landed on next; the branch
is not rebased). Code head 2d1dbc7e4 (later commits touch handoff/ only). Role keke:~/w/n1.

## Item 1 (done, leg 1): libc headers compile beside kernel UAPI headers where the reference's do
- #11917's premise was false: the reference's <sys/resource.h> with <linux/resource.h> fails in both orders. No
  resource.h change. The matrix said otherwise because compile_unit ignored header errors when an assert also failed;
  form.error_sites now counts them (ALIAS-MATRIX-SELFTEST guards it).
- UAPI-PAIR sweep (`alias_matrix.py pairs [--all]`): 13692 units in default scope; 86 libniji-only breaks fixed
  (struct timespec: headers/kernel-guards.tsv + `_STRUCT_TIMESPEC`; <sys/sysinfo.h> owns struct sysinfo). D-X.263.
  Reported, not fixed: asm-generic/posix_types.h first with sched.h/pthread.h/spawn.h/thread_db.h (the 2.41
  sched_attr interface, owner ruling R3) and sys/kd.h; other-ABI kernel headers skipped.
- Leg 2: the leg-1 gate was red only on static table-keys (kernel-guards.tsv had no spec/tools/table_keys.tsv line);
  fixed in 329be5d7a.

## Item 2 (done, leg 2): the reported alias classes at parity
- 35 spec/abi/macro-spellings.tsv rows, each from `alias_matrix.py oracle` (black-box redefinition probes):
  IPTOS_CLASS_CS0..7/MASK, IPTOS_LOWCOST, IPOPT_DEBMEAS in hex; PT_GNU_EH_FRAME 0x6474e550; RUSAGE_THREAD as its
  enumerator; 21 aliases as their target name (IPTOS_PREC_*, IPTOS_MINCOST, IPTOS_CLASS_DEFAULT, IPOPT_MEASUREMENT/
  SEC/SID, ELFOSABI_LINUX, FASYNC, IFNAMSIZ, IPV6_ADD/DROP_MEMBERSHIP, SIGIOT, RUSAGE_LWP).
- IPV6_ADD/DROP_MEMBERSHIP: with <linux/in6.h> first the reference leaves the kernel's definition alone (libc-compat.h
  `__UAPI_DEF_IPV6_OPTIONS`). New optional column `kernel_defined` in macro-spellings.tsv; emit.rs macro_def wraps
  the definition in `# if !(cond)`.
- DLFO_EH_SEGMENT_TYPE: dlfcn.h.in spells it `@@spelling(DLFO_EH_SEGMENT_TYPE)` (new inline token, headers.rs) where
  PT_GNU_EH_FRAME is defined (<link.h> includes <elf.h> first), else the value: D-X.204 (usable with <dlfcn.h> alone,
  an accepted difference) stands. Only difference left: <dlfcn.h> alone, then a program's own
  `#define DLFO_EH_SEGMENT_TYPE PT_GNU_EH_FRAME` warns in libniji, not in the reference (covered by D-X.204's row).
- Result, default scope: 11353 cells, 0 failing, 0 noted, 0 guarded names (was 76 noted + 21 guarded); 13692
  UAPI units, none only the reference compiles. alias_matrix.py now FAILS in default scope on any differing cell and
  on ALIAS-MATRIX-GUARDED; `--all` (pairs beyond default scope, about 2446 cells before) still only reports.

## Jobs (keke, final head 2d1dbc7e4)
- gate headers-kernel-pair-parity-gate-3, plants headers-kernel-pair-parity-plants-3 (8/8 CAUGHT: 3 item 1, 5 item 2;
  rows in handoff/HEADERS-KERNEL-PAIR-PARITY-plants.txt).
- Superseded: headers-kernel-pair-parity-gate (39c78d858, red: static table-keys), headers-kernel-pair-parity-plants
  (39c78d858, item 1 only), headers-kernel-pair-parity-gate-2 and -plants-2 (green, before the health-bound fix
  2d1dbc7e4: tables.rs::load split, one line wrapped).

## Open
- Cost: the alias-matrix header check is ~68 s on keke (the pair sweep ~50 s). Idea not tried: cache per-pair verdicts
  keyed on the two headers' preprocessed hashes.
- --all scope reported cells: next story if wanted (same method: oracle, rows, the matrix).

## Next step
If the gate is red, fix what it names. Then precheck `--jobs headers-kernel-pair-parity-gate-3,headers-kernel-pair-parity-plants-3`, the hand-back.
