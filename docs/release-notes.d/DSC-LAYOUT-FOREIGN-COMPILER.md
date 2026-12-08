---
section: changes
---
- **The Debian source package builds with a compiler other than the pinned one:** the start-up layout check's
  windows per mode (WINDOW-BIN-BYTES), a start-up budget calibrated to the pinned rustc's code generation, stopped
  a build with another rustc that placed one mode's hot code in one window more than budgeted. With a rustc whose
  release differs from `rust-toolchain.toml`'s, the count is now printed as a non-blocking `WINDOW-COUNT REPORT`
  (the windows used against the budget, and that start-up may cost more) and the build goes on. With the pinned
  compiler it blocks as before; every other layout check blocks with any compiler. Products are unchanged.
