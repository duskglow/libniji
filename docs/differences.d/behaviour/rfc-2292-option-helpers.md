---
order: 1130
---
area: RFC 2292 option helpers
libniji: At the end of a walk `*tptrp` becomes NULL; `inet6_option_append` refuses the pad types 0 and 1; `inet6_option_alloc` refuses a negative length (RFC 2292).
glibc: Leaves `*tptrp`; accepts them.
decision: D-15.2
clauses: `s15_5_c_0`
