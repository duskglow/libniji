---
order: 150
---
area: `dlinfo(RTLD_DI_TLS_DATA)` for a `dlopen`ed object with `DF_STATIC_TLS` (initial-exec) whose TLS block the calling thread has not used yet (§27.1, §27.3; phase 14 DL-18)
libniji: The block's address: the block of such an object is placed and initialised in the static surplus at `dlopen` (D-27.39), so it exists before first use, and `dlinfo` gives the address `__tls_get_addr` gives for the module. Gain: the caller gets a block it can use at once, and the answer does not depend on which thread touched what. Registered flag, not implemented: COMPAT-29. An object without `DF_STATIC_TLS` gets its blocks on first access (DL-19) and answers NULL before it, the same as glibc (D-27.95)
glibc: NULL until the calling thread first uses a variable of the block, then the block's address (black-box probe `tools/probe/dl/dladdr/`)
decision: D-27.49, D-27.95; ruling #5521
clauses: `s27_1_c_7`
