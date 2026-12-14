# EXECSTACK-AND-ZONE-REPORT (TF-6), branch task/execstack-and-zone-report, from next (TRUST-REPORT landed)

## Done (leg 1; compiles on keke:~/w/n2: `cargo check -p niji -p niji-boundary --tests` clean; nothing else run yet)
- core/src/time.rs `read_open(sys, fd, path, secure)`: the open file takes `niji_ld::trust::verdict(Kind::Zone)`. Root only when secure; else root, then (only when the owner clause fails) the real user via `sys.getuid()`. Ignored -> no zone and one `trust_report::report` (program empty: core has no program name; debug false). No added syscall on the normal path. core now depends on niji-ld (Cargo.toml; check `cargo xtask static` layering).
- ld/src/trust.rs: `Kind::Zone` bounds now (0, 4 MiB) to keep the documented 4 MiB zone limit (time_load.rs) and not report empty files; unit test updated; new `dir_refusal(mode, uid)`.
- boundary/src/ld/exec_stack.rs: an ignored fragment (`fragment_lists`) and an ignored directory (`open_dir`) call `report` -> `trusted::report_ignored` (its allow(dead_code) removed). The object stays refused. program = the object path; FILE = dir/name built in the read buffer. debug=false (LD_DEBUG=trust is TF-3's).

## Not done
1. Tests. (a) exec-stack: fragment mode 0666 -> object refused AND exactly one record (needs a /dev/log listener; see crates/core/tests/trust_report.rs and syslog_stream for helpers; see how exec_stack_allowlist_untrusted in crates/ld/tests/exec_stack.rs sets up its namespace and whether /dev/log is reachable there). (b) core: world-writable zone file at the default path (time::load unset TZ, default = prefix path) -> UTC result and one record; TZ=:file owned by the real user 0644 still loads.
2. Plants through `cargo xtask plants` (verdict call in read_open, real-user retry, zone report, fragment report, directory report, Zone size bounds), file handoff/EXECSTACK-AND-ZONE-REPORT-plants.txt.
3. clippy, static, `cargo xtask affected --run` gate on keke n2 (sync: `bash ~/src/liella-ops/tools/sync_role.sh --story EXECSTACK-AND-ZONE-REPORT --base origin/next <worktree> keke n2`); tzset row unchanged (`cargo xtask bench --compare --counters`).
4. One-line D-X row: Zone size bounds (0, 4 MiB) and the empty PROGRAM in zone reports.
5. handoff/reports/EXECSTACK-AND-ZONE-REPORT.json, `ops handback-check`, hand-back with JOBS:.
