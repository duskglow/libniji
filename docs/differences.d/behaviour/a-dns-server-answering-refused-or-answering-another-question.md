---
order: 1470
---
area: A DNS server answering REFUSED, or answering another question, over TCP
libniji: As over UDP: `TRY_AGAIN`/`EAI_AGAIN` (the next server is tried; a wrong question is no response, §16.4).
glibc: `NO_RECOVERY`/`EAI_NONAME`; `NO_DATA`/`EAI_NODATA`.
decision: D-16.3
clauses: `s16_4_g_1`, `s16_4_g_2`, `s16_4_f_0`
