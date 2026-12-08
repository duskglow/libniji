---
order: 40
---
area: `libnsl.so.1`: the NIS/YP and NIS+ client (`yp_*`, `yperr_string`, `ypprot_err`, `__yp_check`, the `xdr_yp*`/NIS `xdr_*` routines, `nis_*`, `__nis*`, `readColdStartFile`, `writeColdStartFile`; §29.2)
libniji: A placeholder library: every name is exported at its compat version (so an old program loads) and fails at once as if no NIS domain or server were configured: the YP calls return their `YPERR_*` code, the NIS+ calls a result or status `NIS_UNAVAIL`, the `xdr_*` routines `FALSE`, other pointers `NULL` with `errno` `EOPNOTSUPP` (table in D-29.6). No socket, file or `ypbind` is touched. The error-text helpers return one fixed text ("NIS and NIS+ are not supported") and the `nis_print_*` printers print nothing. No restore option: the protocols trust the network, as for the RPC client.
glibc: Implements the NIS/YP and NIS+ clients (compat only since 2.32).
decision: D-29.6 (owner rulings R13 and 2026-10-27). Tested by `crates/core/tests/s29_legacy_clauses.rs` (`s29_2_c_0`).
clauses: s29_2_c_0
