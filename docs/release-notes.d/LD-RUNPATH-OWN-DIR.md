---
section: changes
---
- **A libniji loader started outside its install directory:** libniji's own sonames (`libc.so.6`,
  `libm.so.6`, ...) still resolve only to the directory the loader was built for, or to `LD_LIBRARY_PATH`.
  When the file there belongs to another C library, the start used to fail with
  ``version `GLIBC_PRIVATE' not found (required by libc.so.6)``. It now says which file is not libniji's
  C library, names the directory the loader takes its libraries from, and points to `LD_LIBRARY_PATH` set to
  the loader's directory. Installed loaders are not affected.
