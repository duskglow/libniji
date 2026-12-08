---
order: 10
---
area: Secure-RPC authentication, key server client and DES API (`ecb_crypt`, `cbc_crypt`, `des_setparity`, `passwd2des`, `xencrypt`, `xdecrypt`, `key_*`, `getpublickey`, `getsecretkey`, `authdes_*`, `authunix_*`, the `netname` helpers; §29.1)
libniji: Exported at their compat versions as stubs: each returns its failure value (`DESERR_HWERROR`, `0`, `-1` or `NULL`; table in D-29.4), sets `errno` to `EOPNOTSUPP`, and touches no network, file or key server. No restore option: the interfaces are insecure by design (DES, trust in the network), so none is offered.
glibc: Implements them (outside its public API since 2.32).
decision: D-29.4 (owner ruling 2026-10-27). Tested by `crates/boundary/tests/s29_rpc_auth_stubs.rs`.
clauses: no clause ID (§29.1)
