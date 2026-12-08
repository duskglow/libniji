---
order: 740
---
area: `freopen(NULL, mode, fp)`
libniji: Only what `fcntl` can change (§12.2): a mode the descriptor's access mode does not allow fails with `EBADF`; `O_APPEND` follows the mode; no truncation.
glibc: Reopens the file on the same descriptor number with the new access mode, and truncates for `w`/`w+`.
decision: D-12.3
clauses: `s12_2_c_3`
