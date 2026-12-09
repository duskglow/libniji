---
section: changes
---
- **`cargo xtask bench --compare` measures libniji's `libc.so.6`:** each benchmark is also built dynamically against
  libniji's `libc.so.6` under libniji's own loader, shown as a `libniji (dynamic)` column with its ratio over glibc
  (dynamic) (and, with `--counters`, its instructions per operation). `<bench>.compare.tsv` gains the
  `niji_dyn_*` columns at its end and `measure.tsv` fills `niji_dyn_ratio`. The libm benchmark and a staged tree
  unpacked on another machine leave the column empty and say why.
