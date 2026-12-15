# LOADER-CACHE-SONAME-3 handoff

Branch task/loader-cache-soname-3, code head 49d7b44d0. Stacks on task/loader-cache-soname-2.

Done (round-2 review fixes only):
- Bind::binds holds the Via::Cache test itself (takes the soname lazily as a closure, so non-cache lookups read none); the four callers lost their own Via tests; the doc is now true.
- cache_binding.rs module doc describes both tests and the mapped-id requirement.
- Plants: handoff/LOADER-CACHE-SONAME-3-plants.txt, 6 CAUGHT (lcs3-binds-via inverts the Via test in binds, so cache hits always bind; lcs3-binds-soname drops the soname check; the dlopen, list and start soname guards re-pinned). No plant removes the Via test outright (a soname check on every path); cache_binding's non-cache lookups all find objects whose soname matches, so it may not catch that.

Note: plants need a --dir on a RAM disk without nosuid (/mnt/zram here); on /dev/shm (nosuid) the set-group-ID secure test fails its baseline. The test fails rather than skips there: a possible follow-up is to skip when the scratch is nosuid.

Next step: none; land.
