---
order: 1910
---
area: `wordexp` arithmetic
libniji: The full POSIX shell arithmetic operator set (§14.10; owner ruling): `$((1<<4))` is 16. `WRDE_SYNTAX`, never a wrong value or a crash, for constructs POSIX does not define, division or modulo by zero, shift counts outside 0–63 and signed overflow.
glibc: Supports only `+ - * /` and parentheses and stops at the first other operator, returning what it has (`$((1<<4))` gives 1, `$(($x=1))` gives `$x`'s value, `$((1=1))` gives 1); a bare variable name is `WRDE_SYNTAX`. libniji refuses every assignment operator (owner ruling).
decision: D-14.5 (owner ruling)
clauses: `s14_10_c_1`, `s14_10_f_0`
