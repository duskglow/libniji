---
section: changes
---
- **Sandboxed processes no longer see repeated `/proc/sys/kernel/overflowuid` opens (D-X.1007, libniji#44):** the
  file-trust check reads the overflow user ID only for a file whose owner is neither root nor the real user, at most
  once in the dynamic loader and once in libc, and a refused read is silent and not retried. Before, a sandbox that
  refuses the open (Firefox's content process broker) saw one refused open, and logged one line, per checked file:
  eight per start.
