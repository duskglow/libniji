---
section: changes
---
- **`dlsym` and `dlvsym` find names of any length (issue #29):** a name or version longer than 4096 bytes was cut
  before the lookup, so `dlsym` returned NULL (gcc-14 libgccjit's `test-long-names`, `test-threads` and
  `test-combination`). The loader now reads every C string it is given whole: symbol names and versions, `dlopen`
  file names, environment entries such as a long `LD_LIBRARY_PATH`, and `ld.so`'s arguments. A `dlerror` text is no
  longer cut at about 8 KiB: it holds the whole name, as stock.
