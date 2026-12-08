# SECCOMP-ACCEPT-NR: accept() issues the accept system call (43), not accept4 (288)

Branch `task/seccomp-accept-nr` (from origin/next 694433c14). Role keke:~/w/n1.

## What changed

- `Sys::accept` (crates/kernel/src/sys.rs) is new. The boundary (crates/boundary/src/sys.rs) implements it on
  x86_64 with `nr::ACCEPT` (43); `accept4` keeps `nr::ACCEPT4` (288). Both go through one helper, `accept_peer`
  (peer buffer and length cell, or NULL for both). aarch64 keeps `accept4` with flags 0 (tagged ARCH; the sweep
  #295 decides).
- `net_compat::accept` takes `flags: Option<u32>`: `None` is `accept()`, `Some` is `accept4()`.
- `csys/syscalls.tsv` gets an `accept` row; the `cargo xtask csys-gen` outputs are regenerated (nr.rs, nr_aarch64.rs,
  ffi_sys*.rs, niji_sysnr.h, niji_sys.h, csys/src/sys/socket.c).
- Decision D-15.9 (records/decisions/D-15/D-15.9.toml; the plan view is train-owned, not regenerated in the tree).
- Release note docs/release-notes.d/SECCOMP-ACCEPT-NR.md.
- Test: conformance/c/s15_accept_seccomp.c, run by `s15_1_c_4_accept_call_under_seccomp` in
  crates/core/tests/s15_sockets_clauses.rs. Forked children under a filter that kills 288 and allows the rest:
  `accept()` must return a connection (peer length 2, AF_UNIX); `accept4()` must die of SIGSYS. The program also
  passes on the reference (built with the host gcc against the host C library).
- Plants: handoff/SECCOMP-ACCEPT-NR-plants.txt (4 plants).

## Probe (black box, strace)

Reference: `accept(3, {sa_family=AF_UNIX}, [110 => 2]) = 6`, `accept4(3, NULL, NULL, SOCK_CLOEXEC) = 7`.
libniji: see the hand-back (the same probe program run through libniji's loader).

## Decisions in force / not to redo

- Smallest fix only (owner 12-01): no other wrapper touched. Yohane's ask 2 (the sweep) is #295's.
- No new public interface; no difference from the reference (none needed: this restores the reference's call).

## Open / next step

None for this story once gate and plants are green. For #295: aarch64 `accept()` still makes `accept4`.
