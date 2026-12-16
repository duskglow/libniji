---
section: changes
---
- **Firefox, Chromium and Electron sandbox TID check (D-22.10, libniji#41):** the thread's kernel ID now sits at
  offset 720 from `pthread_self()` on x86-64, where Chromium's namespace sandbox (also used by Firefox and Electron)
  reads and rewrites it after starting a child with a raw `clone()`, and the sandbox's check now holds. Before, the
  check failed and every Firefox content process aborted at start, so Firefox rendered no page.
