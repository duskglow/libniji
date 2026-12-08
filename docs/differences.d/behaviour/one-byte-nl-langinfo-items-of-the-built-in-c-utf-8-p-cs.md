---
order: 120
---
area: One-byte `nl_langinfo` items of the built-in `C.UTF-8` (`P_CS_PRECEDES`, `_NL_MEASUREMENT_MEASUREMENT`, ...)
libniji: A NUL-terminated one-byte string, as `C` and `POSIX` are on both sides.
glibc: glibc's `C.UTF-8` is a file: its items are packed, so the string runs on into the next item (`en_US.UTF-8` is packed on both sides).
decision: D-7.10
clauses: `s7_4_c_2`
