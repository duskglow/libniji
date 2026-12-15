---
section: changes
---
- A shared object the loader cache names for a library must now be that library: a cache entry whose object has another `DT_SONAME` is skipped and the search goes on with the default directories (also under `dlopen`, even when the object is already loaded under another name). A secure (set-user-ID or set-group-ID) program refuses a library that group or others can write when it comes from the cache or a default directory, libniji's own libraries included. `LD_DEBUG=trust` shows each skip.
