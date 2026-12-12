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
