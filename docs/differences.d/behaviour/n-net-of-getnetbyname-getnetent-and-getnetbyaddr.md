---
order: 1370
---
area: `n_net` of `getnetbyname`/`getnetent`, and `getnetbyaddr`
libniji: The right-aligned number `inet_network` gives (127 is `0x7f`), so `getnetbyaddr` finds what `getnetbyname` returns.
glibc: Left-aligned (`0x7f000000`), which `inet_network`'s numbers cannot find.
decision: D-16.2
clauses: `s16_3_c_0`
