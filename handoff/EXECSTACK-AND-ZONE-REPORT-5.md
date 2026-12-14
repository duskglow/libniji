# EXECSTACK-AND-ZONE-REPORT-5 handoff

Branch task/execstack-and-zone-report-5 (on -4's branch).

Done:
- Red cause: `spec/abi/rust-abi.toml` (lr1) lists the crates the Rust dylib build compiles itself; `niji_trust` was missing, so core's `use niji_trust` did not resolve. Added `niji_trust` to `crates.order` and to `niji`'s externs; `docs/toolchain.md` table and command listing follow. lr1 was never shipped, so its hash is recorded in place (b4a17b0ef811ee2c -> 39fc9a4fcb5903de), as the rename leg did. `cargo xtask test-step rust-dylib` passes (also in the gate job).
- Note (b): a zone file is reported (LOG_AUTHPRIV) only for Owner / Writable refusals; directory, device, too small/large are ignored quietly (time.rs read_open). Test: time_load `zone_file_takes_the_trust_verdict` (TZ naming a directory: no report). Plant zone-report-every-reason.
- Note (c): stale plant zone-real-user-in-secure rewritten against the current `Who { .. }` line; results block removed from the plants file so it reruns.
- Note (a), measured on the same host (Skylake-SP), `init_first_localtime_r(_and_mktime)`: origin/next 36 faults (ratio 1162), this branch 39 (1259), reference 31. The probe runs in `unshare -r`, where host-root zone files stat as the overflow uid: every run takes the rare `unmapped_owner` path (open+read of two /proc files, a few more touched pages). Outside a user namespace, perf fault maps of the same probe: 37 on both trees (the extra pages are not on the ordinary path). So the cost is user-namespace-only, part of ruling #12447/#12448's design. Not loosened: RULING NEEDED (see report).

Not done: nothing else asked. Bound LOCALTIME_RATIO / LOCALTIME_MKTIME_RATIO still 1162 (the test is non-blocking, FAULT-COUNT REPORT).

Next: if the owner wants the 3 faults back, cache `unmapped_owner` in niji_boundary state (read once per process), or make the probe run without a user namespace.
