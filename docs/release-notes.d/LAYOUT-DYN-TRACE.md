---
section: changes
---
- **libc.so.6's start-up code laid out for dynamic programs:** the build now traces libc.so.6 in a dynamically
  linked empty program and a directory-listing tool, both started by libniji's loader, and groups the functions
  they run (the dynamic start path, `atexit` handlers, directory reading, sorting, formatted output) with the
  start-up code libc.so.6 already grouped from the static traces. libc.a's layout is unchanged. The build
  checks that the published libc.so.6 holds the layout it was planned with and every traced function
  (D-X.229). Measured on a Haswell-EP host (page faults per start, programs started by libniji's loader,
  against the same build without this change): an empty dynamic program 50 -> 48, `ls /usr` 116 -> 111,
  `gzip --version` 74 -> 71, `sort --version` 223 -> 219; 17 of 23 measured programs take fewer, 4 the same,
  and `diff --version` and `make --version` one more each (code outside the start-up group that no trace runs
  moved by one window).
