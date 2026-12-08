---
order: 20
---
area: The rcmd family (`rcmd`, `rcmd_af`, `rexec`, `rexec_af`, `rresvport`, `rresvport_af`, `ruserpass`, `ruserok`, `ruserok_af`, `iruserok`, `iruserok_af`, `__ivaliduser`; §15.8)
libniji: Exported as stubs: the connecting calls and `ruserpass` return `-1` with `errno` `EOPNOTSUPP` and touch no network, file or argument; the trust checks always return `-1` and leave `errno` alone. `bindresvport` works as before. No restore option: the protocols send credentials in clear text and trust network addresses, so none is offered.
glibc: Implements them.
decision: D-15.7 (owner rulings R10/R11 2026-11-04). Tested by `crates/core/tests/s15_sockets_clauses.rs` (s15_8_c_1..c_4) and `crates/boundary/tests/s15_sockets_symbols.rs`.
clauses: s15_8_c_1, s15_8_c_2, s15_8_c_3, s15_8_c_4
