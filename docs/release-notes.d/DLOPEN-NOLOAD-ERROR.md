---
section: changes
---
- **`dlopen` with `RTLD_NOLOAD` sets a `dlerror` text when the file cannot be read as an object:** a
  missing file, a directory, a file that is not ELF or one with a bad ELF header gets the same text as
  without the flag, so `dlerror()` after such a failure no longer returns NULL. Asking about any other file
  that is not loaded (a valid object, an executable, an object asking for an executable stack) still returns
  NULL with no text.
