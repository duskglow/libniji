# EXECSTACK-AND-ZONE-REPORT (TF-6), branch task/execstack-and-zone-report, from next (TRUST-REPORT landed)

## Done
Leg 1 (code): core/src/time.rs read_open takes the verdict (Kind::Zone, root then real user when not secure; ignored -> no zone + one report, empty program); ld/src/trust.rs Zone bounds (0, 4 MiB) and dir_refusal; boundary exec_stack.rs reports an ignored fragment/dir (object still refused).
Leg 2 (tests, written; NOT yet run green on the gate):
- crates/core/tests/time_load.rs: `zone_file_takes_the_trust_verdict` (Faulty sendto counts report attempts; 0666/0664 -> UTC + 1; control 0644 read; TZ=:file read; secure + non-root owner -> ignored). Existing tests there now write files with `put_file` (0644: keke's umask 002 made 0664 files = ignored). The secure test s23_6_c_2 expects the user's file ignored unless the user is root. These 3 pass on keke n2 (`cargo test -p niji --test time_load`).
- crates/ld/tests/exec_stack.rs: `exec_stack_allowlist_reports_ignored` (+ LOG_SETUP: tmpfs /dev with devices and shm rbind-ed back, test socket bind-mounted on /dev/log). UNPROVEN: it skips on keke n2 locally because `cargo xtask so` cannot finish there (trace step: no virtual CPU; ungrouped gives a tag mismatch). The tmpfs/bind /dev setup has never run: if it fails in the gate, the test prints SKIP (a skip is NOT acceptable proof; fix the setup, e.g. which /dev nodes ld.so/sh need).
- handoff/EXECSTACK-AND-ZONE-REPORT-plants.txt (8 plants), records/decisions/D-X/D-X.281.toml (reserved D-X.281).

## Next steps
1. Sync (`bash ~/src/liella-ops/tools/sync_role.sh --story EXECSTACK-AND-ZONE-REPORT --base origin/next <worktree> keke n2`), then per developer-flow.md: `cargo xtask precheck` (clippy, static: check core->niji-ld layering), then start gate (`jobrun EXECSTACK-AND-ZONE-REPORT-gate gate -- ...cargo xtask affected --run`) and plants (`cargo xtask plants handoff/EXECSTACK-AND-ZONE-REPORT-plants.txt --dir <RAM dir> --timeout 600`). Read the gate log to confirm exec_stack_allowlist_reports_ignored did not SKIP.
2. tzset row unchanged: `cargo xtask bench --compare --counters` (name the tzset bench; no added syscall expected).
3. Differences/compat rows: none expected (the rule is unchanged, new reports only); zone files writable by group/others being ignored is a new ignore: consider whether it needs a docs/differences.d row + COMPAT id (glibc reads any zone file); decide and say so in the report (ruling item if unsure).
4. handoff/reports/EXECSTACK-AND-ZONE-REPORT.json, `ops handback-check`, hand-back with JOBS:.
