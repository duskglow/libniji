---
order: 20
---
area: `setjmp` (the symbol)
libniji: Does not save the signal mask, as the spec says.
glibc: Its `setjmp@@GLIBC_2.2.5` saves it (BSD behaviour). C programs never see this: `<setjmp.h>` makes `setjmp` mean `_setjmp`. Only a call through the symbol itself (a taken address, another language's binding) differs.
decision: D-21.4 (owner-confirmed)
clauses: `s21_1_c_1`, `s21_1_c_3`
