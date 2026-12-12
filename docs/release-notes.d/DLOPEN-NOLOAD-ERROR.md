---
section: changes
---
- **`dlopen` with `RTLD_NOLOAD` sets a `dlerror` text when the file cannot be opened:** a missing file, a
  directory or a file that is not ELF gets the same text as without the flag, so `dlerror()` after such a
  failure no longer returns NULL. Asking about a valid object that is not loaded still returns NULL with no
  text, as before.
