---
section: changes
---
- **Faster `strptime`, `towctrans`, `setlocale` queries, and `printf`/`snprintf`/`fprintf`:**
  - `strptime` and `strptime_l` now parse locale-independent numeric and ISO formats directly on
    the first input window without scanning trailing bytes or consulting the locale, with faster
    leap-year and January-1 day arithmetic.
  - `towctrans` now handles built-in `toupper`/`tolower` descriptors directly for `C` and `C.UTF-8`
    without loading compiled-locale tables.
  - `setlocale(cat, NULL)` and repeated no-op `setlocale` calls now read `(addr, len)` directly
    from a seqlocked query-entry table cleared atomically on global handle transitions.
  - `vfprintf` and `vsnprintf` improve instruction counts via a single-bound `ToBuffer`,
    single-copy bare `%s`/integer `vsnprintf` paths, single-write lone-integer + trailing-byte
    coalescing in `render_lone`, cold out-of-line unbuffered/unplanned stream paths, and machine
    `memchr` literal-span scanning in `plan_long` while keeping fortified `%wf<N>n` checks and
    `fopencookie` aliasing guards.
