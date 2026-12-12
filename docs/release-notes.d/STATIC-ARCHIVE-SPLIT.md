---
section: changes
---
- **A static program takes only the parts of `libc.a` it uses:** `libc.a` carries libniji's Rust code as one archive
  member per section instead of one large member, so an ordinary static link (no `--gc-sections`) pulls only the
  functions and data its references reach, with the same generated code. `libc.so.6` is unchanged.
