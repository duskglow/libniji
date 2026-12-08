---
order: 2450
---
area: gettext after a catalog file is replaced
libniji: Each lookup checks a loaded catalog against its file (one `stat`: device, inode, size, modification time) and loads a replaced one again.
glibc: Never re-reads it while the binding's directory string is unchanged.
decision: D-7.5 (caching)
clauses: `s7_7_c_0`, `s7_7_c_3`
