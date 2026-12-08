---
order: 1770
---
area: A `fopencookie` stream with no seek hook, after a read (§12.3, §12.4, §12.8)
libniji: As a pipe: `fflush` returns 0, `ftell` and `fseek` return -1 with `errno` `ESPIPE` (POSIX: `ESPIPE` for a stream that cannot seek).
glibc: `fflush` returns -1 with `errno` unchanged; `ftell` -1 with `EIO`; `fseek` -1 with `errno` unchanged.
decision: D-12.34 (ruling #7288). Compatibility option COMPAT-41 (registered).
clauses: `s12_3_c_3`, `s12_8_f_0`; probe in DOCS-CATCHUP-1121's handoff
