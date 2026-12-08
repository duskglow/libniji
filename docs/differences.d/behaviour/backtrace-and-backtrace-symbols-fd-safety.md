---
order: 730
---
area: `backtrace` and `backtrace_symbols_fd` safety
libniji: Async-signal-safe from the first call: no `dlopen`, no allocation, no lock.
glibc: The first call may load the unwinder with `dlopen`.
decision: D-2.7
clauses: `s2_7_f_1`, `s0_6_c0_2_3`
