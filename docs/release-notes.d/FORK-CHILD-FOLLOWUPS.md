---
section: changes
---
- **`fork` child state (D-18.5, D-18.6):** a child forked while another thread was inside `system` keeps `SIGINT` and
  `SIGQUIT` as `fork` copied them (ignored) instead of getting back the actions that call saved; its own `system`
  ignores both while it waits (POSIX). A child of a process whose threads have ended reuses their cached memory for
  its first thread instead of mapping a new stack (its address space no longer grows by one stack per child).
