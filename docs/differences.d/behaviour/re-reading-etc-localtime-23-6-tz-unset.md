---
order: 2920
---
area: Re-reading `/etc/localtime` (§23.6, `TZ` unset)
libniji: An implicit `tzset` checks it at most once per second, so a replacement is seen up to one second late; an explicit `tzset` checks at once. The identity includes the modification time in nanoseconds and the size, so a replacement within the same second is seen.
glibc: Checked at every implicit `tzset`; a replacement within the same second as the file's previous modification time is not seen, even at an explicit `tzset` (probed 2026-10-05: Tokyo rewritten in place by Berlin within a second stayed Tokyo; a rewrite a second later was seen at the next `localtime`).
decision: D-23.6 (owner ruling 2026-10-05)
clauses: `s23_6_c_3`, `s23_6_g_0`
