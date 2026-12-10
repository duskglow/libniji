# RELEASE-SNAPSHOT-1210B: snapshot 2026-12-10.2 of 0f20730ba (Go TLS #30, powl on cores, start-up alignment) - IN PROGRESS (shift 3 next)

Branch `task/release-snapshot-1210b`. Snapshot head `0f20730baf07aaabaee74747bcf5ed0d4f0dabd1` (origin/next at start,
commit date 12-10 15:28Z), serial **2026-12-10.2**, previous 2026-12-10.1 (`~/w/.scratch/RELEASE-SNAPSHOT-1210A/st101`).
State `~/w/.scratch/RELEASE-SNAPSHOT-1210B/st102`; scripts in `~/w/.scratch/RELEASE-SNAPSHOT-1210B/` (hosts.toml kit.sh
lint.sh start.sh status.sh waitsteps.sh aside.py insert_notes.py run-probes.sh probes/ float/ gotls/). Build role
**keke ~/w/n4** (synced to this branch at 0f20730ba; leave it there until smoke, source, debs, gate, plants and heapnode
have ended, then sync the branch and run the branch gate).

## Done (shift 1)
- Kits, mismatches 0 / lint 0: mei ~/work/snap-20261210.2 (skylake-sp, 28613 files), keke ~/work/snap-20261210.2
  (zen1, 7169), keke ~/work/snap-20261210.2-role (role, 1532; previous role kit copied mei -> agent -> keke
  ~/work/snap-20261210.1-role, identical to 1210A's rolekit-prev). Tools in ~/work/RELEASE-SNAPSHOT-1210B/ on both.
- Release notes f52a32193 (pushed): snapshot-2026-12-10.1 notes inserted; dropped LOADER-OBJECT-RECORD,
  SCANF-INPUT-WINDOW, STDIO-PERF-FOLLOWUPS, SYSCALL-WRAPPER-PLAIN-PATH (held by ff1a0bf92 and described); kept
  BENCH-COMPARE-LIBC (undescribed), GO-TLS-EMPTY-IMAGE, LIBM-POWL-ON-CORES, REPEAT-BUILD-ONCE (this snapshot's).
  ~/work/release-notes-pending/ emptied: both files moved to scratch notes-pending-moved/.
- Go TLS (step 0) on keke, real cgo programs: trixie go1.24.4 from the LAN mirror (sha256 checked;
  GOROOT /dev/shm/claude/rs1210b-go/root/usr/lib/go-1.24; getgo.sh re-fetches it). gotls.sh builds `netuser`
  (net cgo resolver + os/user, Go's internal link by default) and `cgoc` (own C, -linkmode=internal) against the
  extracted libc6/libc6-dev, PT_INTERP = extracted loader, run kernel-started and `ld.so PROGRAM`; plus `cgoc-static`
  (gcc -static against the deb's libc.a). **12-10.1 baseline (keke ~/work/RELEASE-SNAPSHOT-1210B/gotls-101.txt):
  PT_TLS vaddr 0 filesz 0 memsz 8; both dynamic programs rc 127 "the TLS image lies outside the object's segments"
  (kernel-started and ld.so); static rc 0; stock all rc 0.** This reproduces #30.
- Probe baseline on 12-10.1 debs on keke (tag base101; probe-results/): = 1210A's results except the stock trixie
  atanhl(0.5L) line (Zen 1 ...54bc vs Skylake-SP ...54bb: stock's own x87 result differs by CPU class). Compare the
  12-10.2 run with base101 (same CPU class).

## In progress
- Driver: debs attempt 1 (snap-20261210-2-debs-1) rc 1, wall 10251 s: the reference `build.sh system` in the clean
  root hit tools/hottext/runner.sh's gdb `timeout 900` (rc 124) on loaded keke; everything else in the step passed
  (SRC 18 ok, REPREPRO rc 0 x2 with 9 entries, NMU 7 suffixed + 2 plain, WEB rustc-web 9/9); check-system,
  check-symbols and MVEC failed only on the empty debs/system. Set aside with aside.py (stamp + evidence + kit logs in
  scratch debs-attempt1/), driver restarted 19:42Z (run-2.log); **debs attempt 2 = snap-20261210-2-debs-2**. Team
  finding #57 (the guard is inside the package build, so a loaded distribution builder can fail too).
- Shift 2 (21:43Z): debs attempt 2 rc 1 (wall 7576 s): `timeout 900` on trace 8 again, now in the .dsc build (ROOT
  identical=0, REPREPRO dsc FAIL) and the rustc-web root (WEB FAIL); build.sh system/coexist and binNMU passed. No
  trace-path change since 12-10.1. Set aside with aside2.py (scratch debs-attempt2/: stamp, evidence, job log, kit
  logs); the stamp's inputs are a marker, so the next driver start runs attempt 3. Driver NOT running.
  **Blocked on a ruling: team request #58, flag #10381** (recommended: attempt 3 on mei, or on keke kept free; plus
  a fix story for the guard). Go toolchain re-fetched on keke (/dev/shm had been cleaned; getgo.sh).
- Ruling (coordinator 21:53Z on #10381): attempt 3 on mei; TRACE-GUARD-CPU and HOT-TRACER-INT3 fix the guard. Role
  class moved: hosts.toml role = mei ~/w/release-snapshot-1210b (sync_role.sh --story from scratch wt-snap, a
  detached worktree at 0f20730ba, tree ad9c386b) and kit mei ~/work/snap-20261210.2-role (1542 files = keke's).
  Driver restarted 22:05Z (run-3.log).
- **debs attempt 3 PASS** (wall 3093 s): ROOT identical=9, SRC 18 ok, REPREPRO rc 0 x2 (9 entries each), NMU 7 +0yohane1
  + 2 arch:all plain, WEB 9/9 (scratch debs3-summary.txt, debs3-system.txt).
- **Go TLS on 12-10.2 (keke, Zen 1): PASS**: netuser and cgoc dynamic rc 0 kernel-started and via ld.so (12-10.1: 127),
  cgoc static rc 0 against the deb's libc.a; PT_TLS filesz 0 memsz 8 (probe-results/gotls-102.txt).
- **Probes on 12-10.2: PASS**, outputs identical to base101 apart from the deb names (probe-results/*-new.txt,
  ulp-new.txt, truth-new.txt). Gate, plants, heapnode now run on mei with the rest of the driver.

## Shift 2 end (~23:57Z): driver running on mei + keke (run-3.log)
- Gate attempt 1 failed at once: the mei tree was synced without `--base`, so there was no .changed list
  (`xtask affected: no git history and no .changed list`). Set aside (aside_step.py, scratch gate-attempt1/), tree
  re-synced with `--base origin/next` (.changed empty, merge_base 0f20730ba, same as keke n4), driver restarted:
  **gate attempt 2 = snap-20261210-2-gate-2 running** in mei ~/w/release-snapshot-1210b.
- Plants PASS (wall 1170 s). heapnode rc 101: all 9 heap_meta_products tests panic with "the products are missing: run
  `cargo xtask so`". The mei tree has no target/niji because smoke built the products on keke n4. That is the move,
  not libc (12-10.1 heapnode rc 0).
- Mid-run verdict (scratch verdict-mid1.txt): real NEW lines so far are heapnode rc 0 -> 101 (above) and start-up
  rows −2..−8 instructions with the same faults (startup/kstart/rstart zen1, pie0 134332 -> 134330). The rest are
  unrun steps.

## Exact next steps
1. `sh ~/w/.scratch/RELEASE-SNAPSHOT-1210B/status.sh` (driver alive? the background waitsteps wait-all-2.txt ends at
   2 h). Wait for gate-2 to end (it runs in the same mei tree).
2. heapnode rerun: after gate-2 has ended, `ssh mei 'tar -C ~/w/release-snapshot-1210b -xzf
   ~/work/snap-20261210.2-role/products.tgz'` (smoke's products at the same head) and check
   `cd ~/w/release-snapshot-1210b && sha256sum -c ~/work/snap-20261210.2-role/products-so.sha`. Then stop the driver
   (`pgrep -f "validate.py run --state /home/claude/w/.scratch/RELEASE-SNAPSHOT-1210B/st102"`, `kill <pid>`; never
   pkill -f, which kills the calling shell), `python3 -I ~/w/.scratch/RELEASE-SNAPSHOT-1210B/aside_step.py heapnode
   attempt1-products-missing-after-role-move`, `sh ~/w/.scratch/RELEASE-SNAPSHOT-1210B/start.sh`. If the products in
   the tarball are not enough, run `cargo xtask so` in the tree as a jobrun job (label rs1210b-...).
3. Verdict (`python3 -I tools/snapshot/validate.py verdict --state <st102> --prev <1210A st101>`), triage NEW lines
   (A-67 is next free; one allowed.toml commit each; KNOWLEDGE "Recurring verdict differences": compare the p<prev> set
   to see whether start-up moves come from the libraries; y13 size if ld.so changed; mint changed_from_previous 5 -> 0
   expected; cdiff TOTAL lines like with like). cdiff on skylake-sp takes ~2.5 h.
4. Staging: the driver's stage step stages keke ~/release-staging/snapshot-2026-12-10.2/; cross-check its SHA256SUMS
   against the mei role kit's debs (12 names, tilde -> '.').
5. Branch gate on the final branch head: sync keke n4 (`sync_role.sh --story RELEASE-SNAPSHOT-1210B --base origin/next
   /home/claude/w/RELEASE-SNAPSHOT-1210B keke n4`) and run the gate there (jobrun label rs1210b-...), then precheck,
   handoff, report json, `ops handback-check`, hand-back (brief format; JOBS names the debs-3/gate/plants labels +
   branch gate).
6. Clean up at the end: `git worktree remove ~/w/.scratch/RELEASE-SNAPSHOT-1210B/wt-snap`.
Evidence for the hand-back: scratch debs3-summary.txt, debs3-system.txt, probe-results/{gotls-102,ulp-new,truth-new}.txt,
role STATE.md (all shift 2 results). Team posts this shift: #58 request, #59 note, #60 finding; flag #10381 (ruled).
Wall so far: run started 16:00Z.
