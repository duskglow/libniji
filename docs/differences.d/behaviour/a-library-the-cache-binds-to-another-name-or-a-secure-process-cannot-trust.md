---
order: 30
---
area: A shared object found through the loader cache whose `DT_SONAME` is another name, and, in a secure (`AT_SECURE`) program, one that group or others can write, found through the cache or a default directory (TRUSTED-FILES-DESIGN section 4, D-X.287)
libniji: On a cache hit the object's `DT_SONAME` must equal the name looked up, be that name followed by `.` and more (a development link), or be absent; any other entry is skipped, the search continues with the default directories, and the event is reported (kind `library`). The same holds for `dlopen` by name, whether or not the object is already loaded under another name. A secure program also skips such a library when its mode lets group or others write, whichever of the cache or a default directory led to it, libniji's own libraries in their directory included (the mode comes from the open file's `fstat`, no added system call). No restore option: the guard rejects only a binding the cache cannot have made by itself (a stale or swapped cache) and a library any local user could replace, so a flag that admitted them would only re-open that, and a cache written by libniji's `ldconfig` never trips it.
glibc: Uses the cache's answer without comparing the object's `DT_SONAME`, and takes a library from the cache or a default directory whatever its mode.
decision: D-X.287 (owner ruling R3 2026-12-12 and ruling #12478 2026-12-14). Tested by `crates/trust/src/trust.rs` unit tests and `crates/ld/tests/cache_binding.rs` (start, `--list` and `dlopen`, plain and set-group-ID).
clauses: `s27_1_c_1_1`
