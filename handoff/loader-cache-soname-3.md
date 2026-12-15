# LOADER-CACHE-SONAME-3 handoff

Branch task/loader-cache-soname-3, code head 49d7b44d0. Stacks on task/loader-cache-soname-2.

Done (round-2 review fixes only):
- Bind::binds holds the Via::Cache test itself (takes the soname lazily as a closure, so non-cache lookups read none); the four callers lost their own Via tests; the doc is now true.
- cache_binding.rs module doc describes both tests and the mapped-id requirement.
- Plants: handoff/LOADER-CACHE-SONAME-3-plants.txt, 6 CAUGHT (one removes the Via test in binds, one the soname check; the dlopen, list and start soname guards re-pinned).

Note: plants need a --dir on a RAM disk without nosuid (/mnt/zram here); on /dev/shm (nosuid) the set-group-ID secure test fails its baseline. The test fails rather than skips there: a possible follow-up is to skip when the scratch is nosuid.

Next step: none; land.
