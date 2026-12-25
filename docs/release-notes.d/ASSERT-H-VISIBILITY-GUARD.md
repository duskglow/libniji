---
section: changes
---
- **`<assert.h>` visibility guard on repeated inclusion (libniji#48):** `<assert.h>` now guards its `extern`
  failure function declarations (`__assert_fail`, `__assert_perror_fail`, `__assert`) against re-declaration on
  repeated inclusion while still re-evaluating the `assert` and `assert_perror` macros against `NDEBUG`, so
  re-including `<assert.h>` or `<cassert>` inside `#pragma GCC visibility push(hidden)` (as in `tinygltf`) keeps
  default linkage for `__assert_fail`.
