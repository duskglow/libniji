# RELEASE-SNAPSHOT-1209C: snapshot 2026-12-09.2 of e0eb6cee9 (x87 hyperbolics, ls -l heap) - SNAPSHOT-READY

Branch `task/release-snapshot-1209c`. Snapshot head `e0eb6cee94f1cbf8c6baef1532e2649fce2d91b6` (origin/next at start,
commit date 12-09 11:43Z), serial **2026-12-09.2**, previous 2026-12-09.1 (`~/w/.scratch/RELEASE-SNAPSHOT-1209B/st091`).
State `~/w/.scratch/RELEASE-SNAPSHOT-1209C/st092`; scripts in `~/w/.scratch/RELEASE-SNAPSHOT-1209C/` (kit.sh lint.sh
hosts.toml start.sh status.sh waitsteps.sh aside.py allow.py allow2.py insert_notes.py probes/ float/).

## Result
- Verdict: `SNAPSHOT-READY e0eb6cee94f1cbf8c6baef1532e2649fce2d91b6`: 114 pass, 0 fail, 0 not run; 0 new, 39
  recorded; report.txt has no FAIL or NEW line.
- Recorded this run (serial '^2026-12-09\.2$', one commit each): A-59 y13 loader debug file 588424 -> 589936 bytes
  (ld.so sha256 566082d1... -> cba1d2aa...; ld.so links niji-rt, heap.rs changed with LS-HEAP-FOOTPRINT-2);
  A-60/A-61 startup/kstart/rstart on Zen 1 / Skylake-SP: every libniji row +17 user instructions, -1 user page fault,
  system calls unchanged, 2026-12-09.1's products measured at their own 12-09.1 values in the same runs, reference rows
  unchanged (the libraries; the only start-up-reachable change between the heads is crates/rt/src/heap.rs).
- g14b, g14bstock, fp, dlcd end rc 1 as at 12-09.1 (the verdict passes them).
- cdiff rc 0, 7725 s: `RESULT rerun=1 rerun-kept=25 rerun-dropped=0` (= 12-09.1).
- debs (shift 1): ROOT identical 9/9, SRC 18/18, REPREPRO rc 0 x2 (9 entries each), NMU rc 0, WEB rustc-web 9/9.
- Staging: keke ~/release-staging/snapshot-20261209.2/ (driver stage step): 12 files, `sha256sum -c` 12 OK, and each
  equal to the shiki role kit's file. Source sha256: .dsc f27afbcc5e496f31b6789842c7caa5db19ef63516210180eccf9a67e9db197af,
  orig d4b7c91ce9ef26209866f1e6146ad9087fadf7cd0c3a11e48d95b9777832722d, debian
  0a5400920bb0b2995df7c76caff0e24660e4a5068bfd5260f4ca0797308cf586.
- Probes on the 12-09.2 system debs (mei ~/work/RELEASE-SNAPSHOT-1209C/*-new*.txt; fixed harness, team #56): p1-p6
  9/9 ok dyn and static = stock (static links libniji's libc.a); ISO-2022-JP and UTF-7 round trips ok, bytes = stock;
  float-parse smoke niji dyn and static = trixie 2.41 on every line; x87 hyperbolic (ruling #9718, judged vs the
  exact value): libniji dyn and static within 0.420 ulp on all 34 lines (correctly rounded), stock up to -1.580 ulp;
  distance to stock (information): 6 lines differ, worst 2 ulp (tanhl 0.5L, where stock is 1.580 ulp off); domain
  lines (-nan bits, errno 33/34, acoshl(1.0L) = 0) identical to stock.
- Branch gate: shiki ~/w/sh3 synced to f6494c42d, label release-snapshot-1209c-gate (clippy + static + affected).

## Decisions in force
- Ruling #9718: x87 hyperbolic lines are judged against the exact value (float/truth.py); distance to stock is info.
- Release notes 78e29f526 (12-08.2, reproduces 1209B's cce9aa8d8) + 434900ce4 (12-09.1).

## Not to redo
Everything above. The coordinator publishes the tag and tells Yohane.

## Next step
None for this story beyond the hand-back. Next snapshot: next free A-id A-62 (unless 1209B's or this branch lands
other ids first; check every release-snapshot branch); cdiff baseline rerun=1 kept=25.
