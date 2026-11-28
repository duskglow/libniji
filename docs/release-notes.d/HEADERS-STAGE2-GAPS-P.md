* Headers: the function-like macros over public function names now match the reference per language and
  optimization level. In C++ no header defines `fwrite_unlocked`, `tolower_l` or `toupper_l` as a macro any more,
  and `<ctype.h>` defines no classification macro when the C++ library asks for none (`__NO_CTYPE`), so a C++
  program or library may declare functions of those names (llvm-19's own `fwrite_unlocked`). In C, `tolower`,
  `toupper`, `fread_unlocked`, `fwrite_unlocked`, `tolower_l`, `toupper_l`, the `gettext` family and the byte-order
  functions of `<netinet/in.h>` are macros whenever the compiler optimizes, not only under `_FORTIFY_SOURCE`.
  New: `isascii_l`, `toascii_l` and the deprecated `sigmask` under `_DEFAULT_SOURCE`/`_GNU_SOURCE`, and the
  `<stdbit.h>` functions as function-like macros.
* `<nss.h>` declares `struct gaih_addrtuple` (systemd's NSS modules and tests).
