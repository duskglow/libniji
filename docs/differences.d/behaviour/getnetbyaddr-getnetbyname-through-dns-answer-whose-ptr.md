---
order: 1380
---
area: `getnetbyaddr`/`getnetbyname` through `dns`, answer whose PTR target cannot be read (damaged answer)
libniji: NULL with `h_errno` HOST_NOT_FOUND (NSS status NOTFOUND), so the caller can tell the lookup failed.
glibc: NULL with `h_errno` 0. (COMPAT-13)
decision: D-16.2
clauses: `s16_3_c_0` (`ns_networks_dns_damaged_answers`)
