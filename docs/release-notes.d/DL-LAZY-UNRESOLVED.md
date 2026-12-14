---
section: changes
---
- **`dlopen` with `RTLD_LAZY` (D-27.121):** an object whose functions call into another object not loaded yet now
  opens; each such function is looked up at its first call (an object opened later with `RTLD_GLOBAL` can define
  it), and a call that still finds no definition ends the process with `symbol lookup error` and status 127, as
  with the reference. Xorg's video drivers, opened before the modules that define their calls, load again.
  Start-time objects are still bound when the program starts.
