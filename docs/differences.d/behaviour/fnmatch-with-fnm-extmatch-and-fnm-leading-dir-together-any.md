---
order: 2050
---
area: `fnmatch` with `FNM_EXTMATCH` and `FNM_LEADING_DIR` together (any other flags, any locale; 16 pattern/subject pairs probed: `!(a)` on `a/b`, `a/`, `a/b/c`; `!(b)` on `b/c`; `!(*.c)` on `a.c/d`; `!(a)/*` on `a/b/c`; `+([ab])c`, `*([ab])c` and `+(a\|b)c` on `ab/c`, `a/b/c`, `b/c`; `+([ab])/c` on `a/b/c`)
libniji: The pattern matches the whole string, or an initial segment followed by `/`, exactly as for a plain pattern (GNU manual, `FNM_LEADING_DIR`): `!(a)` matches `a/b` (the whole string is not `a`); `+([ab])c` does not match `ab/c` (neither the whole string nor the segment `ab` has the `c`). `FNM_LEADING_DIR` only ever adds matches. Gain: correctness (the documented definition; one rule for plain and extmatch patterns). Registered flag: COMPAT-18 (this option was first numbered COMPAT-11, which `__libc_freeres` registered earlier, then COMPAT-13, which the `h_errno` option took; it moved so each id names one option).
glibc: The answers in this combination differ from that rule: `!(a)`-style patterns answer no match where the whole string matches, and `+([ab])c`-style patterns answer a match on `ab/c`. Without `FNM_EXTMATCH`, or without `FNM_LEADING_DIR`, the two agree on these pairs.
decision: spec §14.7; owner ruling #1823 (coordinator, provisional 2026-10-24; owner confirms)
clauses: `s14_7_c_0`, `patterns_equal_the_reference` (`KNOWN`, `fc` extmatch corpus)
