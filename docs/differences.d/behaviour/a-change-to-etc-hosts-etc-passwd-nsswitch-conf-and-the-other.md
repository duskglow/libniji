---
order: 1290
---
area: A change to `/etc/hosts`, `/etc/passwd`, `nsswitch.conf` and the other name-service files
libniji: Seen within about one second while the cache is enabled (changes are detected by `stat`, at most once a second per process, and shared with every process of the same user); at once with the cache disabled or after `niji_nscache_invalidate`.
glibc: Without nscd, seen at the next lookup; with nscd, after nscd's own time-to-live.
decision: D-16.10
clauses: `s16_1_c_0`, `s16_1_g_2`, `s16_1_g_3`
