---
section: changes
---
- **libc.so.6's start-up code laid out for dynamic programs:** the build now traces libc.so.6 in a dynamically
  linked empty program and a directory-listing tool, both started by libniji's loader, and groups the functions
  they run (the dynamic start path, `atexit` handlers, directory reading, sorting, formatted output) with the
  start-up code libc.so.6 already grouped from the static traces. libc.a's layout is unchanged. The build
  checks that the published libc.so.6 holds the layout it was planned with and every traced function
  (D-X.229). Measured on a Zen 1 host (page faults per start, programs started by libniji's loader): an empty
  dynamic program 56 -> 54, `ls /usr` 124 -> 118, `gzip --version` 78 -> 74, `sort --version` 226 -> 221; 20 of
  23 measured programs take fewer, none more, and none runs more instructions.
