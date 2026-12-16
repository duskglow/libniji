---
section: changes
---
- **One data model under `-m32` (D-X.290):** a 32-bit compile (`gcc -m32`, `clang -m32`) against libniji's headers
  now sees one consistent ILP32 model: `__WORDSIZE` is 32, `SIZE_MAX`, `INTPTR_MAX` and the other `<stdint.h>`
  and `<limits.h>` limits are the compiler's, `PRId64` and the other 64-bit `<inttypes.h>` formats are `"lld"`,
  `quad_t`, `u_int64_t` and the other public twins match their reserved types, and the 64-bit file types
  (`off64_t`, `ino64_t`, ...) are 8 bytes. The x86-64 headers are unchanged. libniji still ships x86-64 only.
