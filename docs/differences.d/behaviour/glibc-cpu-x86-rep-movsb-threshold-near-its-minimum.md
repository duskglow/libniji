---
order: 2820
---
area: `glibc.cpu.x86_rep_movsb_threshold` near its minimum
libniji: Any value from the listed minimum 0x100 is taken.
glibc: A CPU-dependent minimum above 0x100 applies (0x100 not taken on the probe host). Only the copy instruction differs, never a result: timing only.
decision: D-1.8, D-4.14; `docs/tunables.md`
clauses: `s1_8_c_0_syntax`
