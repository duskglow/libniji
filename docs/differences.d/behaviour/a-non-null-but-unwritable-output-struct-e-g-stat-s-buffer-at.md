---
order: 940
---
area: A non-NULL but unwritable output struct (e.g. `stat`'s buffer at a `PROT_NONE` or unmapped address)
libniji: `SIGSEGV` in the user-space copy-out (the fault is at the caller's own bad address; nothing is written elsewhere; no privilege boundary).
glibc: `EFAULT`.
decision: Owner-accepted 2026-10-09 (liella-historic:handoff/efault.md; not a security issue)
clauses: `s0_6_c0_1_1`, `s0_6_c0_1_3`
