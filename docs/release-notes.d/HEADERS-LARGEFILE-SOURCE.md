---
section: changes
---
- **`_LARGEFILE_SOURCE` declares `fseeko` and `ftello` in every language mode:** `<stdio.h>` under
  `-std=c99 -D_LARGEFILE_SOURCE` (aom's build flags) declares both, as with the reference; under a strict mode with
  `_LARGEFILE64_SOURCE` alone the headers show the `*64` functions without `off64_t` and the other names the
  reference keeps for POSIX modes.
