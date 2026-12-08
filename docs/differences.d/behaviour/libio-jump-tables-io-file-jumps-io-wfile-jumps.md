---
order: 260
---
area: libio jump tables `_IO_file_jumps`/`_IO_wfile_jumps`
libniji: 168 zero bytes in read-only data (the manifest's size); libniji's stdio never calls through them and its `FILE` holds no pointer to them. Gain (security): overwriting a stream's words or a table redirects no call, so no per-call vtable check is needed.
glibc: Read-only tables of function pointers that its streams dispatch through.
decision: D-12.15, R15-3 (IO-VTABLES)
clauses: `s12_13_c_0`, `sym__IO_file_jumps`, `sym__IO_wfile_jumps`
