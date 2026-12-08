---
order: 170
---
area: Symbol binding in `libc.a`
libniji: Every definition is WEAK (renamed `__niji_libc_<name>` internally, D-X.14), so a program's strong definition of any function wins.
glibc: WEAK only for the names in the `scope` column of `spec/abi/versions.tsv` (1142 of ~4300 archive definitions); the rest are GLOBAL, so a duplicate definition is a link error. `libc.so.6` matches glibc exactly (WEAK-EXPORTS, enforced by `cargo xtask so`).
decision: D-X.14; COMPAT-3
clauses: no clause ID (archive binding: owner ruling 2026-10-05, D-X.14)
