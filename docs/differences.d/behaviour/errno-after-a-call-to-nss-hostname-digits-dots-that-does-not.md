---
order: 1310
---
area: `errno` after a call to `__nss_hostname_digits_dots` that does not fail (a success, or a name that is not a number), when `/etc/resolv.conf` does not exist
libniji: Unchanged.
glibc: `ENOENT`, left over from its failed read of the resolver configuration. Both conform: a successful call may change `errno` (spec §0); found by the 5.10 guest, whose root has no `resolv.conf` (PJ-17, 2026-10-06). `digits_dots_products` compares `errno` only on failure lines (negative status) on such a machine.
decision: spec §0
clauses: `s16_1_c_5`
