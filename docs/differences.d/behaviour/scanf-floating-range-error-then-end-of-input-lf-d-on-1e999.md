---
order: 1080
---
area: `scanf` floating range error, then end of input (`%lf %d` on `1e999`)
libniji: `errno` is `ERANGE`: a floating conversion whose result is out of range is reported as `strtod` reports it, whatever follows in the format. Compatibility option COMPAT-21 registered, not implemented: no program can depend on the range error vanishing only when a later directive meets end of input, and restoring it would add a test to every scan that ends there.
glibc: `errno` is the value it had on entry when the floating field ends at the end of input and a later directive then reaches it; `ERANGE` otherwise.
decision: D-12.26
clauses: `s12_7_c_3`
