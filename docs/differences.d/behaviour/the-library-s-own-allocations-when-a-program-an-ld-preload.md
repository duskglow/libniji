---
order: 2770
---
area: The library's own allocations when a program, an `LD_PRELOAD` library or a tool replaces the malloc family
libniji: Go through the replacement from the end of relocation on (a static program: from its start), except: the loader's data (`ld.so` keeps its object tables in its own mappings, which `dl_iterate_phdr` and `_dl_find_object` read without a lock, so `dlopen` and `dlclose` make no call to the replacement); blocks aligned above 16 bytes (a replacement need provide only `malloc`, `free`, `calloc` and `realloc`). `iconv_open` and `pthread_create` make no allocation the replacement sees; `closedir` keeps a few directory buffers for the next `opendir` instead of freeing them. A static program that defines part of the family without `realloc` (for example `malloc` alone) links, and the library keeps its own allocations in its own heap; one that defines `realloc` is routed.
glibc: `dlopen`, `iconv_open` and `pthread_create` allocate through the replacement; `closedir` frees its buffer. A static link of a program that defines `malloc`, `free` or `calloc` without the whole set fails with a multiple-definition error.
decision: D-X.156 (ruling #7583; no compat option: routing the loader's tables through a replacement would give up lock-free readers, and the other cases have no allocation to route; a link failure for a partial set is not a behaviour to restore)
clauses: no clause ID (GNU C Library manual, "Replacing malloc")
