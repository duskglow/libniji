---
section: changes
---
- **The Debian source package builds with a Debian-built rustc:** a Rust toolchain whose `compiler_builtins` carries
  compiler-rt's x86 CPU model (Debian's rustc: `x86.c.o`, with the constructor `__cpu_indicator_init` and the
  state `__cpu_model`) stopped the build at libresolv.so.2's own-code check. That object is now left out of the
  library's archives when nothing in the library calls it, so neither its constructor nor its state reaches
  `libc.so.6`, `libc.a`, `libm.so.6` or `libresolv.so.2`. Products built with rustup's toolchain are unchanged.
