---
order: 1830
---
area: Regex stacked or nested `+` repeats (`b*` followed by 24 or more `+`, `((a)+)+...`)
libniji: Compile: one copy of the operand per `+`, so the program grows about linearly. `{m,}` with m >= 2 and bounded repeats still multiply. There is no fixed size cap (D-14.8 as amended): a pattern compiles as far as the process's limits (`RLIMIT_AS`, `RLIMIT_DATA`, cgroups) allow, then `REG_ESPACE`; with no limit and default overcommit the kernel's OOM killer may end the process, as with the reference.
glibc: `REG_ESPACE` from about 24 stacked `+` on `b*` (each `+` doubles the program; 12 stacked take 10 s and 882 MB). A resource limit, not syntax.
decision: D-14.8 (owner ruling 2026-10-10); COMPAT-4
clauses: `s14_9_f_0`
