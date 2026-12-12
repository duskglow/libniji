# TRUST-REPORT (TF-2 of TRUSTED-FILES-DESIGN)

Branch task/trust-report (stacked on task/trust-verdict-2, not on next; sync with `--base origin/task/trust-verdict-2`).

## Done (leg 2)
- Built on shiki:~/w/sh4; lib, integration (4 tests incl. a real set-group-ID copy, whose secure state is read from the status file's Gid: line because its /proc/self/auxv is unreadable to its own user) and niji-ld tests pass. `Identity::key` test added. clippy clean.
- Gate job `trust-report-gate`: 24 suites ok, 12737 tests pass; only `cargo xtask static` failed: 4 tests lacked `no spec clause` tags. Tags now added (re-sync).
- Plants file handoff/TRUST-REPORT-plants.txt (16 plants; marker-owner and send-flags declared equivalent = untested gaps, to report). First run REFUSED two plants matching 2 sites; anchors fixed (excl, send-flags). Sync rc 4 = BUSY while a gate runs.

## Next steps
1. Sync; run `cargo xtask static` on sh4 and fix leftovers; run plants: `jobrun trust-report-plants3 plants -- sh -c ". ~/.cargo/env; cd ~/w/sh4 && cargo xtask plants handoff/TRUST-REPORT-plants.txt --dir /mnt/zram/claude/TRUST-REPORT/plants-3 --timeout 600"`; fix any WARN/MISSED.
2. Rerun the affected gate only if static changed code (tests are green otherwise); name the label.
3. Gaps to state: R5 marker bound = name-length bounded + tmpfs cleared at boot only; another-owner marker untested (non-root); DONTWAIT flags untested; loader LD_DEBUG=trust flag reading not wired (TF-3).
4. handoff/reports/TRUST-REPORT.json, `ops handback-check`, hand-back with `JOBS:` line.

## Leg 3
Static rc 0. Plants trust-report-plants5: 13 CAUGHT, 2 EQUIVALENT, 0 survived (results in handoff/TRUST-REPORT-plants.txt). Gate trust-report-gate was green (12737) before tag-only edits. Remaining: nothing; hand back.

## Leg 4 (TRUST-REPORT-2, branch task/trust-report-2, role keke:~/w/n4, synced with --base origin/next since trust-verdict-2 is in next)
- Review blockers done: the marker check is a predicate on the status (`owns_marker`); unit test `marker_owner_type_and_mode` injects another owner, root, modes, set-user-ID, directory, symlink. `a_full_or_absent_logger_drops_the_record_without_blocking` fills a never-read logger queue (fresh senders until a fresh one is refused) and runs a report in a child under the hang guard: `Dropped`, not blocked. MSG_NOSIGNAL: not observable (unconnected, never shut-down private socket gives no EPIPE); plant declared equivalent.
- Test binary kept; why in the commit's TESTS: line (s26 is the generated syslog(3) clause file with a process-wide logger lock; syslog_stream and secure_env are other fixtures).
- Plants now in handoff/TRUST-REPORT-2-plants.txt (16 plants; supersedes TRUST-REPORT-plants.txt).
- Jobs: gate trust-report-2-gate, plants trust-report-2-plants (keke). If s03_memory_symbols kernel_pages_place_a_later_segment... alone fails again: it is S03-PLACEMENT-UNDER-LOAD's, not this branch's.
- Not here: LD_DEBUG=trust wiring is TF-3 (LOADER-FILES-TRUST).
- Results: gate trust-report-2-gate rc 0 (24 suites, 12741 passed, 0 failed); plants trust-report-2-plants 15 CAUGHT, 1 EQUIVALENT (send-nosignal), 0 survived; send-dontwait is caught by the test's hang guard.
- Next step: none; land.
