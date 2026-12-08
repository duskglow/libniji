---
order: 250
---
area: `_IO_getline`/`_IO_getline_info` with a delimiter outside 0..255
libniji: Always compares by the delimiter's low byte, as `getdelim` does.
glibc: Compares a byte already in its buffer by the low byte, but a byte obtained by a refill as the full `int` (so it never matches): the result depends on the buffer state.
decision: D-12.15 (owner guidance 2026-10-02, §1.4: a consistent choice over a state-dependent artifact)
clauses: `s12_13_c_0`, `s12_5_c_5`
