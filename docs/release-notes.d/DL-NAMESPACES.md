---
section: changes
---
- **`dlmopen` (D-27.110):** `dlmopen` is provided (`GLIBC_2.34`, and `GLIBC_2.3.4` for programs built against older
  releases): `LM_ID_NEWLM` loads a separate copy of a library and its dependencies into a new link-map namespace,
  with its own lookup scope; `dlopen` from code in a namespace loads into it, `dlinfo(RTLD_DI_LMID)` names it, and
  debuggers find each namespace through `_r_debug`'s `r_next`. The known limitation "`dlmopen` is not provided yet"
  is lifted. A program that never calls `dlmopen` pays nothing for it.
