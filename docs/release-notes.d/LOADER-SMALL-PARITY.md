---
section: changes
---
- **Loader parity fixes:** `$PLATFORM` expands to `haswell` only on Intel CPUs of level x86-64-v3 or above and to
  `x86_64` elsewhere (AMD included), as probed on the reference. `dlopen("linux-vdso.so.1")`, with or without
  `RTLD_NOLOAD`, returns the vDSO's handle; `dlsym` and `dlvsym` on it find the vDSO's functions and `dlclose`
  succeeds (`RTLD_GLOBAL` does not add the vDSO to the global scope, and `dlinfo` does not accept its handle yet). A
  library loaded at start without `DT_SONAME` is now in the local scope of each library that needs it, so `dlsym`
  through such a library's handle finds its symbols.
