# TRUST-REPORT (TF-2 of TRUSTED-FILES-DESIGN)

Branch task/trust-report (stacked on task/trust-verdict-2, which is not yet on next). Head: see git log.

## Written, committed, NOT yet built or run (nothing compiled so far)
- `crates/core/src/trust_report.rs` (`niji::trust_report`): `report`, `report_to` (log path and marker dir named; the tests' hook), `Report`, `Setting {secure, debug}`, `Outcome`. Order: in-process key table (32 slots, full = seen) -> LD_DEBUG line on stderr (plain only) -> seccomp (`system::seccomp_mode` != Some(0) = Filtered, no marker) -> /dev/shm marker (not for secure) -> socket+sendto(MSG_DONTWAIT|MSG_NOSIGNAL). Priority 82 = AUTHPRIV|CRIT (R4). No timestamp in the datagram (RFC 3164 lets the receiver add it).
- `crates/ld/src/trust.rs`: `Identity::key(kind)` (FNV-1a, never 0). `exec_list::debug_asks_for(value, category)`.
- `crates/boundary/src/ld/trusted.rs`: `report_ignored(kind, id, why, file, program, secure, debug)`; dead code until TF-3 wires the readers. The loader's LD_DEBUG=trust flag: reuse `exec_stack::log_acceptance`'s /proc/self/environ scan with `debug_asks_for(.., b"trust")` (not done).
- `crates/core/tests/trust_report.rs` + `tests/oracle/kill_socket_trap.c`: 20 processes -> 1 record; new identity -> +1; squatted marker (0644) -> still reported; secure -> no marker, empty stderr; seccomp kill on socket -> exit 0, no record, no marker.

## Next steps (in order)
1. Sync to shiki:~/w/sh4 and build: `cargo test -p niji --lib trust_report`, `cargo test -p niji --test trust_report`, `cargo test -p niji-ld --lib`. Expect compile fixes (e.g. `Scratch::as_path`, `Buf` const generics, `cast_unsigned` MSRV, clippy lints in niji and niji-boundary).
2. Known gaps: (a) the secure test passes `secure: true` itself; the brief wants a set-group-ID copy (tests/secure_env.rs style: copy the test binary, chgrp to a supplementary group, chmod g+s) that reads AT_SECURE from /proc/self/auxv; add or state it. (b) R5 "size bound and cleanup" of markers: only name-length bounded and tmpfs-cleared at boot so far; say so or add a cheap bound. (c) Marker also needs the clause "EEXIST with another owner's marker does not silence": tested only with a 0644 own file (non-root cannot make another owner's).
3. Plants through `cargo xtask plants` on each clause: seccomp skip, O_EXCL/EEXIST handling, mode/owner check of the marker, secure writes no marker, secure prints nothing, sendto flags, priority, field cap/control-byte filter, in-process table, `Identity::key` covers every field.
4. `cargo xtask clippy`, `cargo xtask static`, `cargo xtask affected --run`; the gate and plants jobs (labels e.g. trust-report-gate, trust-report-plants). Cost: none on the common path; show the start rows unchanged against origin/next products.
5. Decision: D-X.253 text (R1) is recorded by TRUST-VERDICT as D-X.254; nothing new needed here unless the marker bound is decided.
6. handoff/reports/TRUST-REPORT.json, `ops handback-check`.

Nothing was run, so no job labels exist yet.
