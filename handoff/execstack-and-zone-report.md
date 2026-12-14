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

## Leg 3 (this session) state
- Done: lock files refreshed (core->niji-ld), long lines wrapped, differences row docs/differences.d/behaviour/a-zone-file-that-group-or-others-can-write.md (no COMPAT flag; ruling item for the report: confirm no flag, a security guard shared with the loader's trust rule). glibc probe: reads a 0666 zone file (JST), confirmed.
- precheck was red only on lock-fresh/fuzz-check (fixed) and health long_lines (fixed); clippy and msrv ok. Rerun `cargo xtask precheck --jobs <labels> --head <sha>` at the end.
- Job labels must be lower case: execstack-and-zone-report-gate / -plants. Plants dir used: /dev/shm/claude/EXECSTACK-AND-ZONE-REPORT/plants-1 (use plants-2 next).
- Plants run 1 (8 plants): 5 CAUGHT, 3 SURVIVED:
  * zone-real-user-in-secure: the guard `!secure &&` in time.rs was redundant with the verdict's own secure flag. FIXED: guard removed, plant now mutates the closure `Who { secure, ..}` to `secure: false` (rerun to see it CAUGHT).
  * fragment-report-off, directory-report-off SURVIVED with the test "ok" and no SKIP seen in the plant log: the test may return early silently (`let Some(c) = corpus("report") else { return }`), or the log socket never gets records, or the asserts are weak. NEXT: on keke after the gate ends, run `cargo test -p niji-ld --test exec_stack exec_stack_allowlist_reports_ignored -- --nocapture` in the plants warm copy (/dev/shm/claude/plants-warm/n2; it has products), find why the mutant passes, fix; a skip is never proof.
- Gate execstack-and-zone-report-gate was still running when this leg ended (tree before the guard removal); read ~/logs/execstack-and-zone-report-gate.log, then rerun after the next sync.

## Leg 4
Plants 8/8 CAUGHT on the final tree (plants-6). Test fix: LOG_SETUP binds the socket over the target of /dev/log (tmpfs over its directory): a tmpfs over /dev hid the scratch dir under /dev/shm. The gate found core->niji-ld selecting niji-math: trust.rs and sha256.rs moved to crates/trust (niji-trust, no_std, forbid unsafe); lock files and crates/Cargo.toml exclude updated. NOT done: tzset bench row (`cargo xtask bench --compare --counters mktime_new_york`).

## Leg 5 (EXECSTACK-AND-ZONE-REPORT-2)
clippy and static clean on the inherited head. Plants 8/8 CAUGHT (execstack-and-zone-report-2-plants). tzset/mktime counters measured on head (mei): mktime_new_york 766.0 instr/op (glibc 1436.9), localtime_r_new_york 393.4 (glibc 6479.7); no before run (the change adds no syscall, runs only on zone load). Gate 1 failed only because my concurrent bench build removed the products (not a code fault); rerun as -gate-2. Do not run a bench build while a gate runs in the same role.
Nothing left but the hand-back.

Gate-3: only 2 fails: hot_text_products init_first_localtime_r(_and_mktime) (probe runs in unshare -r: host-root zone files stat as uid 65534, so the owner rule ignores them -> UTC). Ruling #12447 asked (recommend dropping the owner check, keep group/other-writable). Next: apply the answer in crates/core/src/time.rs read_open + trust.rs Zone, update the differences row, rerun gate and plants.

## Leg 6 (EXECSTACK-AND-ZONE-REPORT-3), ruling #12447/#12448 applied
Who gains `unmapped_owner: Option<u32>` (niji-trust): the overflow uid is an owner only when given and not secure. core/time.rs read_open computes it only after an Owner refusal and only for uid == /proc/sys/kernel/overflowuid with /proc/self/uid_map not "0 0 4294967295" (`time::unmapped_owner`). Loader callers (ld trusted.rs, exec_stack.rs) pass None: no loader behaviour change. Differences row updated (no new flag). Gate 3 green (probes pass), plants 3/3 CAUGHT. Threat-model review item: the rule "overflow-uid owner accepted inside a non-initial user namespace, never when secure".
Nothing left but the hand-back.
