---
section: changes
---
- **A failed overflow user ID check no longer widens file trust (D-X.1008):** fixes a trust-boundary bug in libniji.
  When the dynamic loader is owned by the overflow user ID (root's loader seen inside a user namespace, such as
  `unshare -r`) and `/proc/sys/kernel/overflowuid` or `/proc/self/uid_map` could not be read, a secure (setuid or
  setgid) process trusted every file owned by the overflow user ID. Now a check that cannot tell whether that ID is
  mapped trusts nothing on that ground.
- **What users may notice (D-X.1008):** when `/proc/sys/kernel/overflowuid` cannot be read, the files of a loader
  owner that is not root (a co-installed libniji) are no longer trusted through the loader-owner rule; they are
  ignored and reported. A `/proc/self/uid_map` that cannot be parsed now counts as unknown, not as mapped.
