---
order: 140
---
area: The legacy objects `__ctype_b`, `__ctype_tolower`, `__ctype_toupper`, `__ctype32_b`, `__ctype32_tolower`, `__ctype32_toupper` (`GLIBC_2.2.5` only) before the first `setlocale` that changes the global `LC_CTYPE`, and in the built-in `"C.UTF-8"`
libniji: Before that `setlocale` they point at their own copies of the `"C"` tables (the same contents as the tables `__ctype_b_loc` and the other accessors return, at other addresses). In the built-in `"C.UTF-8"` the three `__ctype32_*` tables are the `"C"` ones. Every other global locale's tables are stored into them by `setlocale`, as the reference does.
glibc: Contents are unaffected before the first `setlocale`; in `"C.UTF-8"` the `__ctype32_*` entries 128-255 (U+0080..U+00FF) have no class and map to themselves (spec/behaviour/ctype-objects.md). No compatibility option: no binary binding these versions is known (LG-0c sweep); giving the built-in `"C.UTF-8"` its own 32-bit tables would remove the second part (D-5.13).
decision: D-5.13
clauses: no clause ID (§5.1 ⚑ COMPAT)
