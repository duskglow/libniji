---
section: changes
---
- `aio_suspend` now fails with `EINTR` whenever a signal handler runs on the calling thread during the call, including one that runs just before it sleeps or between two of its sleeps (it could sleep out its timeout instead).
