---
section: changes
---
- **Reproducible start-up layout (D-27.118):** building one source twice now gives the same `libc.a` and `libc.so.6`
  layout. The build's trace of its threaded fork probe no longer depends on which thread the build host happened to
  schedule first.
