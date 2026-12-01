---
section: changes
---
- **Programs built against an older C library find `exp2`, `expf`, `exp2f`, `logf`, `log2f`, `powf` and
  `pthread_getattr_np` (Aqours report):** `libm.so.6` and `libc.so.6` now also export these names at `GLIBC_2.2.5`, the
  version such programs bind; before, only the newer default versions were there and the loader stopped with
  `undefined symbol: log2f` (upstream's Rust 1.94.0 `cargo` and `rustc`, among others). Each old version behaves as
  stock's: the old `logf` and `log2f` return a NaN with the sign bit clear for a negative argument.
