---
order: 40
---
area: `glibc.cpu.x86_shstk=off` in a static program
libniji: Vetoes the shadow stack that `glibc.cpu.hwcaps=SHSTK` asks for, in either order, as in a dynamic program. No compatibility option: the two differ only when one tunable string both asks for and vetoes the shadow stack, and leaving out `x86_shstk=off` gives the glibc result.
glibc: A static program enables and locks the shadow stack for `hwcaps=SHSTK` with `x86_shstk=off` in either order; a dynamic one is vetoed.
decision: D-21.6
clauses: `s21_1_g_0`
