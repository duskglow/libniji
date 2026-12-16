---
section: changes
---
- **Firefox, Chromium and Electron content processes start (D-22.10, libniji#41):** the thread's kernel ID now sits
  at offset 720 from `pthread_self()` on x86-64, where Chromium's namespace sandbox (also used by Firefox and
  Electron) reads and rewrites it after starting a child with a raw `clone()`. Before, the sandbox's check failed and
  every content process aborted at start, so Firefox rendered no page.
