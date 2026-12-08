# HEADERS-LSEEK-AND-SYSCALL-NAMES-3: handoff

Branch task/headers-lseek-and-syscall-names-3 = task/headers-lseek-and-syscall-names-2 (4bd9daa33) merged with
origin/next (d61f781ea). Role shiki:~/w/sh2.

## Conflict resolution (xtask/src/headers.rs, the only conflict)
next added the macro-casts table (MACRO_CASTS, Tables::casts, D-X.204); the branch added the macro-groups table
(MACRO_GROUPS, Tables::macro_groups, D-X.201), at the same three places:
1. the table path constants: both constants kept (casts, then groups);
2. the Tables struct fields: both fields kept with their doc comments;
3. the Tables constructor: one line with `casts, macro_groups` (each side had dropped the other's field).
The two features compose: the group emitter (Gen::macro_group) emits each member through macro_def, which applies
casts; no group member (L_SET/L_INCR/L_XTND) is in spec/abi/macro-casts.tsv. Every other file merged clean.

## Proof
- headers-gen on the role: generated libc-include identical to the committed tree (rsync -c: no difference).
- hcheck1: header_check 0 failed of 27867, form module included (1098 FORM-DIFF rows, all accepted; none for
  L_SET/L_INCR/L_XTND/SYS_mseal/SYS_uretprobe).
- `git diff origin/next -- docs/differences-from-glibc.md`: empty; the row stays the fragment
  docs/differences.d/behaviour/sys-uretprobe-and-sys-mseal-sys-syscall-h.md.
- pre1: precheck GREEN; gate1: see the report.
- No code changed beyond the merge, so no new plants (the first story's 3 plants stand).

## Next step
None: handed back.
