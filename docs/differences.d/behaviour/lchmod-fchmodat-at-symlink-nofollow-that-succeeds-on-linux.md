---
order: 2900
---
area: `lchmod`/`fchmodat(AT_SYMLINK_NOFOLLOW)` that succeeds on Linux before 6.6 (no `fchmodat2`)
libniji: `errno` untouched.
glibc: `errno` left `ENOSYS` (from the failed `fchmodat2`).
decision: X3 (D-C0.1), D-13.9
clauses: `s13_7_c_1`, `s0_6_c0_1_2`
