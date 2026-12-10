# RELEASE-SNAPSHOT-1210A: snapshot 2026-12-10.1 of ff1a0bf92 (printf, scanf, loader record, heap growth) - IN PROGRESS (shift 2: cdiff NEW)

Branch `task/release-snapshot-1210a`. Snapshot head `ff1a0bf92ee34c14875a54ceec69833dc6eb1553` (origin/next at start,
commit date 12-10 00:05Z), serial **2026-12-10.1**, previous 2026-12-09.2 (`~/w/.scratch/RELEASE-SNAPSHOT-1209C/st092`).
State `~/w/.scratch/RELEASE-SNAPSHOT-1210A/st101`; scripts in `~/w/.scratch/RELEASE-SNAPSHOT-1210A/` (kit.sh lint.sh
hosts.toml start.sh status.sh waitsteps.sh allow3.py insert_notes.py run-probes.sh probes/ float/).

## Result
- Verdict (shift 1 end, 05:26Z): `NOT-READY: cdiff` - 114 pass, 0 fail, 0 not run; 1 new, 39 recorded. The NEW line: `NEW cdiff row-added: diffutils ac:.:am_cv_filesystem_timestamp_resolution 2.41-only` (to classify: shift 2). @VERDICT@
- Recorded this run (serial '^2026-12-10\.1$', one commit each): A-62 y13 loader debug file 589936 -> 602752 bytes
  (ld.so sha256 cba1d2aa... -> 3f02b67b...); A-63/A-64 startup/kstart/rstart on Zen 1 / Skylake-SP: every libniji
  row 21.3k-26.7k fewer user instructions and 2-3 fewer user page faults (pie0 Zen 1 155637 -> 134332, faults
  51 -> 48), system calls unchanged, 2026-12-09.2's products measured at their own values in the same runs,
  reference rows unchanged (the libraries: crates/ld changed with LD-START-TABLE-WALKS-2, LOADER-OBJECT-RECORD-4,
  DYN-START-FAULTS-REST); A-65 mint asprintf row 2/2 -> 1/1 allocations in all 5 link modes, now = stock
  (PRINTF-ONE-ENGINE-2: asprintf collects on the stack first).
- 13 steps end rc 1 as at 2026-12-09.2 (hp4 yb9 yb10 gn g14b g14bstock ystage2cmp fp dlcd drp drp-ref yhc y14); the
  verdict passes them.
- cdiff: rc 0, 8307 s, `RESULT rerun=1 rerun-kept=25 rerun-dropped=0` (= 12-09.2); TOTAL packages=437 differing=4 (12-09.2: 0). @CDIFF@
- debs: ROOT identical 9/9, SRC 18/18, REPREPRO rc 0 x2 (9 entries each), NMU 7 suffixed + 2 plain, WEB rustc-web 9/9
  (mmdebstrap rc 0, product check 9/9). Extract: scratch handback-debs.txt.
- Staging: keke ~/release-staging/snapshot-20261210.1/ (driver stage step): 12 files, `sha256sum -c` 12 OK, each
  equal to the mei role kit's file. Source sha256: .dsc 8bbd348dc8beb62a70d383859afb4470b3dbdba9e1486285aaa892751f2f9006,
  orig d4c4e13ed382d876fb2970d4ffb93b67664a2ee06a00e3e3193c2717a4de3225, debian
  2ca1403319581c86d9de595265ec37a071ae2b22c0ca4d6129eee60194c1f3a6.
- Probes on the 12-10.1 system debs (= staged; mei ~/work/RELEASE-SNAPSHOT-1210A/*-new.txt): p1-p6 9/9 ok dyn and
  static (libniji's libc.a) = stock, lines identical to 12-09.2; ISO-2022-JP and UTF-7 round trips ok, bytes = stock;
  float-parse smoke niji dyn and static = trixie 2.41 on every line; x87 hyperbolic (ruling #9718): libniji within
  0.42 ulp of the exact value on all 34 lines (stock up to 1.58), truth file identical to 12-09.2; distance to stock
  6 lines, worst 2 ulp (tanhl 0.5L); domain lines (acoshl(1.0L)=0, atanhl(+-1)=+-inf errno 34, acoshl(0.5L) -nan
  errno 33) identical to stock.
- Branch gate: not run yet (waited for cdiff on mei, A-28 rule). @GATE@

## Decisions in force
- Ruling #9718: x87 hyperbolic lines are judged against the exact value (float/truth.py); distance to stock is info.
- Release notes f644cef4f: snapshot-2026-12-09.2 notes inserted; LIBM-LD-HEADS-ON-CORES dropped (described); kept
  BENCH-COMPARE-LIBC (undescribed) and LOADER-OBJECT-RECORD, SCANF-INPUT-WINDOW, STDIO-PERF-FOLLOWUPS,
  SYSCALL-WRAPPER-PLAIN-PATH (this snapshot's: the coordinator's published 12-10.1 notes describe them).

## Not to redo
Everything above. The coordinator publishes the tag and tells Yohane.

## Next step
Shift 2: classify the cdiff NEW (diffutils am_cv_filesystem_timestamp_resolution, a timing-dependent automake conftest; the 4 differing rows; cdtool results on mei ~/work/snap-20261210.1/cdtool/configure-diff/), record A-66 if host noise (else BLOCKED), rerun verdict, sync the branch to mei s1, run gate release-snapshot-1210a-gate, fill the @ markers, report json, handback-check. After this story, next snapshot: next free A-id after this story's last (check every release-snapshot branch);
previous state ~/w/.scratch/RELEASE-SNAPSHOT-1210A/st101; kits mei ~/work/snap-20261210.1-role, mei
~/work/snap-20261210.1, keke ~/work/snap-20261210.1; lint forbids ff1a0bf92, e0eb6cee9. mint's changed_from_previous
goes 5 -> 0 at the next snapshot (a NEW line again; the asprintf row itself stays 1/1).
