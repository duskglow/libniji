---
section: changes
---
- **`warn_unused_result` in the headers matches the reference's declarations:** `abs`, `labs` and `llabs` are
  declared with it under `_FORTIFY_SOURCE`; `malloc`, `calloc` and `aligned_alloc` only under `_FORTIFY_SOURCE`;
  `strdup` and `strndup` without it. A build with `-fno-builtin -Werror=unused-result` now succeeds or fails as it
  does against the reference. With builtins enabled the compiler's own knowledge of these functions applies as
  before.
