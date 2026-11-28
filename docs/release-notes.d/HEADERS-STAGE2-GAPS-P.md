---
section: changes
---
- **Function-like macros over function names:** match the reference per language and optimization level. In C++ no
  header defines `fwrite_unlocked`, `tolower_l` or `toupper_l` as a macro any more, and `<ctype.h>` defines no
  classification macro when the C++ library asks for none (`__NO_CTYPE`), so a C++ program may declare functions of
  those names (llvm-19's own `fwrite_unlocked`). In C, `tolower`, `toupper`, `fread_unlocked`, `fwrite_unlocked`,
  `tolower_l`, `toupper_l`, the `gettext` family and the byte-order functions of `<netinet/in.h>` are macros
  whenever the compiler optimizes, not only under `_FORTIFY_SOURCE`. New: `isascii_l`, `toascii_l` and the
  deprecated `sigmask` under `_DEFAULT_SOURCE` or `_GNU_SOURCE`, and the `<stdbit.h>` functions as function-like
  macros.
- **`struct gaih_addrtuple`:** `<nss.h>` declares it (systemd's NSS modules and tests).
