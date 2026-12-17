---
section: changes
---
- **Sandboxes that refuse `/proc/sys/kernel/overflowuid` keep the local time zone (D-X.1009):** when that file
  cannot be read but `/proc/self/uid_map` can, the file-trust check decides from `uid_map` alone, which gives the same
  answer a successful read gives. A root-owned `/etc/localtime` seen from a user namespace that maps only the user's
  own ID (a Firefox content process) is trusted again outside secure mode, so the process uses the zone, not UTC.
  This fixes the known limitation in the `snapshot-2026-12-17.1` notes wherever `uid_map` is readable; when it is
  refused too, such files are still not trusted on that ground.
