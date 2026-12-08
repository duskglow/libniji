---
order: 1410
---
area: `getaddrinfo` when every source is unavailable, or the hosts file is missing
libniji: `EAI_FAIL`; `EAI_SYSTEM` with `errno` (h_errno `NO_RECOVERY`) for an unreadable file.
glibc: `EAI_SYSTEM` with `EBUSY`; not found.
decision: D-16.2
clauses: `s16_2_f_0`, `s16_1_c_2`
