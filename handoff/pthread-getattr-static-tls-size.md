# PTHREAD-GETATTR-STATIC-TLS-SIZE: handoff (end of shift 1)

Branch `task/pthread-getattr-static-tls-size`, role n4 on keke. Code head 1ae528fba (pushed, synced to n4, clean).
Claim posted: team channel #32. Decision id D-22.32 reserved (`ops reserve`).

## Decisions in force (D-22.32, records/decisions/D-22/D-22.32.toml)
- `rt::thread::Layout` gains `stack_lo`/`stack_size`: the reported stack ends at `top = guard + page-rounded stack`;
  the initial sp is `top - 16` (it was `(tls & !15) - 16`, which sat in the TLS alignment gap). Size = requested
  (default or attribute) rounded down to `max(64, TLS align)`; 0 requested -> whole stack. boundary `create_inner`
  stores `(base + lay.stack_lo, lay.stack_size)`; the user-stack case is unchanged.
- No RULING NEEDED: the requested-size report and the usable range both hold (the reported size is <= the stack).
- Not matched, by design (in D-22.32's body; INFORMATIONAL for the report, possible differences fragment
  later, via docs/differences.d once DIFFERENCES-DOC-FRAGMENTS lands, never by editing the train-owned doc):
  stock's range holds its TLS block; stock EINVAL for explicit sizes that cannot also hold a big TLS block (100000 B:
  16384..100033) where libniji succeeds; stock raises a small default with big TLS (`ulimit -s 100`, 100000 B TLS:
  110592 vs libniji 102400); stock reports a reused cached larger stack (history-dependent, 8384512).

## Evidence (keke, ~/work/PTHREAD-GETATTR-STATIC-TLS-SIZE/probe)
- probe.c / run_probe.sh (all cases in one process, TOUCH=1 rewrites the range, ulimit 8191/100/unlimited) and
  run_probe2.sh (one case per fresh process, 22 sizes); base products ../base-niji, after ../after-niji (built from
  the code of 1ae528fba). Outputs base/ (stock_*, niji_*) and after/ (niji_*, p2_*).
- Stock static == stock dynamic in all of them. After: libniji == stock for every fresh-process size; the remaining
  diffs are only the 4 classes above. All libniji lines: rc 0, frame in range, whole range rewritten, tls_in 0.
- check1 job (rt unit tests thread::, s22_2_c_4 with the 3 new conformance programs incl. reference run, clippy): rc 0.

## Jobs started at the end of shift 1 (keke)
- pthread-getattr-static-tls-size-gate1 (`~/bin/gate 12G ... cargo xtask affected --run`)
- pthread-getattr-static-tls-size-plants1 (7 plants, handoff/PTHREAD-GETATTR-STATIC-TLS-SIZE-plants.txt,
  dir /dev/shm/claude/PTHREAD-GETATTR-STATIC-TLS-SIZE/plants-1)

## Shift 2 (08:00-10:30Z)
- plants1: 7/7 CAUGHT (results committed in handoff/PTHREAD-GETATTR-STATIC-TLS-SIZE-plants.txt; guard-in-range
  dies with status 139 in all three programs).
- gate1 AND gate2 ended rc 143 at the same point: ~50 s after `pass2: 100 test binaries copied` (the native pass of
  niji's clause tests, running next to niji-boundary's native/exports pass). No FAIL line; the gate wrapper's
  epilogue is missing, so a SIGTERM hit the gate's process group. Team #37 (PTHREAD-STACK-RLIMIT-ONCE: not them).
- Isolated, both halves pass: probe3 (`--only` the 51 niji-boundary targets + lib) rc 0, native + exports passes
  ok; probe4 (`--only` the 157 niji targets) rc 0, native ok. strace runs (trace1/2) were useless: gdb in `so`
  and fork-heavy tests hang under ptrace.
- gate3 = the full gate under ~/work/PTHREAD-GETATTR-STATIC-TLS-SIZE/termwatch.py (copy in scratch): it blocks
  SIGTERM, sigwaitinfo -> run5/sigterm.txt names si_pid + its ancestors' cmdlines, run5/ps-N.txt a ps forest;
  step logs copied to run5/affected-steps. rc 0 -> gate3 is the gate (same command, wrapped).

- gate3: every test green (11186 passed, 54 conformance); red only on `cargo xtask static` records: D-22.32 cited
  its unit test as `thread.rs::tests::<fn>`; fixed to `thread.rs::<fn>` (9d3d63671); static1 green after sync.
- gate4 (12G) rc 143 again; the watcher recorded si_pid=1 uid 0: systemd stopping the scope. Cause: OOM in the
  gate scope (gates 1/2/4 peaked 12.89e9 > 12G; keke oom_kill counter 3 = those three; gate3 peaked 12.63e9).
  Nothing to do with the change; team #41. `sudo -n journalctl ...` to read the system journal was REFUSED
  (classifier); not retried. gate5 = the same with `~/bin/gate 16G` (the flow's limit).

- gate5 (16G, same command under termwatch): GREEN, 21 suites, 11186 passed, 54 conformance, oom_kill=0, peak
  11.9e9 B. Report: handoff/reports/PTHREAD-GETATTR-STATIC-TLS-SIZE.json. Then precheck1 (--jobs gate5,plants1).

## Next steps (if a later shift is needed)
- precheck1 red: fix what it names (plants1 predates the records-only fix 9d3d63671; if precheck calls it stale,
  re-run plants as plants2 with the same file), new precheck label, update the report's jobs, handback-check.
0. Done: jobwait gate5 (16G). Green: precheck with --jobs gate5,plants1 (static1 too if accepted).
   Old step, done: jobwait gate3. Red with run5/sigterm.txt: read the sender; if libniji code (pass2 = libniji processes) caused
   it, it is this branch's bug to fix; if a tool/test harness, post a finding and decide.
1. `~/bin/jobwait` each (call it alone; no sleep). Gate red: `ops team read --open` / `team known-red` first.
   Plants: guard-in-range should die by SIGSEGV in the thread's rewrite loop (check its log shows no
   `stack_bounds: ... size` line, i.e. the fault caught it); any MISSED: fix the test or plant, plants2.
2. Copy plants results.txt into handoff/ (prose; keeps jobs fresh), commit, push, sync.
3. Precheck job: `cargo xtask precheck --jobs pthread-getattr-static-tls-size-gate1,pthread-getattr-static-tls-size-plants1 --head <sha>`
   (~15 min, as a jobrun job, new label each run). Red on records keys/static: fix, re-run with new labels.
4. Report json handoff/reports/PTHREAD-GETATTR-STATIC-TLS-SIZE.json (impact: correctness, the static default 8388668
   -> 8388608 and the explicit-size values; measured true), role STATE.md/log.md line, team post "claim #32 done",
   `ops handback-check`, hand back COMPLETE with JOBS: check1, gate1, plants1, precheck<n>.
