---
section: changes
---
- **`<arpa/nameser.h>` and C++ programs with their own `QUERY`:** the 111 BIND 4 names of
  `<arpa/nameser_compat.h>` (`QUERY`, `NOERROR`, `SERVFAIL`, `T_A`, `C_IN`, ...) now expand to the matching
  `ns_*` enumerators (`ns_o_query`, `ns_r_noerror`, ...) instead of integer literals. A C++ program that includes the
  header and then declares its own identifier with one of those names, such as `enum class state { QUERY, ... }`
  (nodejs through c-ares), compiles again. Values are unchanged. The names now
  need `<arpa/nameser.h>` (or `<resolv.h>`), which declares the enumerators, and in `#if` they evaluate as 0.
