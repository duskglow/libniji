---
order: 30
---
area: ONC RPC client, port mapper and server calls (`clnt_create`, `clntudp_create`, `clntudp_bufcreate`, `clnttcp_create`, `clntunix_create`, `clntraw_create`, `authnone_create`, `callrpc`, `clnt_broadcast`, `pmap_*`, `getrpcport`, `get_myaddress`, `rtime`, the `svc*_create` constructors, `svc_register`, `svc_unregister`, `registerrpc`, `xprt_register`, `xprt_unregister`, `svc_sendreply`, `svcerr_*`, `svc_getreq*`, `svc_run`, `svc_exit`, `svcudp_enablecache`, `_authenticate`, `_seterr_reply`; §29.1)
libniji: Exported at their compat versions as stubs: each fails at once with its failure value (`NULL`, `0`, `-1`, `RPC_SYSTEMERROR`, `AUTH_FAILED`, or no effect; table in D-29.5), sets `errno` to `EOPNOTSUPP` and, for the client, port mapper and transport constructors, `rpc_createerr` to `RPC_SYSTEMERROR` with `re_errno` `EOPNOTSUPP`. No socket, file or port mapper is touched and a caller's socket stays open; `svc_run` returns at once. The `clnt_*err` printers, `__rpc_thread_createerr`, `bindresvport` and `_rpc_dtablesize` work as before, so a program can print why its call failed. No restore option: the protocols trust the network (no authentication beyond the secure-RPC flavours already stubbed), so none is offered; the earlier UDP reply-source option (COMPAT-12) is withdrawn with the client.
glibc: Implements them (outside its public API since 2.32).
decision: D-29.5 (owner rulings R13 and 2026-10-27; D-29.4's remaining items). Tested by `crates/boundary/tests/s29_rpc_clnt_svc_stubs.rs`.
clauses: no clause ID (§29.1)
