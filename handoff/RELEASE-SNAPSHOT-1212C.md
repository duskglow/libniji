# RELEASE-SNAPSHOT-1212C: snapshot 2026-12-12.3 of e7228f225 (libniji#33, mesa MAP_ANON) — shift 2 handoff

Branch `task/release-snapshot-1212c`. Snapshot head `e7228f2254acb18f54266b92a952661959e294d4`, serial **2026-12-12.3**,
previous 2026-12-12.2 (`~/w/.scratch/RELEASE-SNAPSHOT-1212B/st122`). State `~/w/.scratch/RELEASE-SNAPSHOT-1212C/st123`;
scripts in that scratch dir (start.sh, status.sh, waitsteps.sh, waitall.sh, waitnew.sh + newfails.py, aside_step.py,
layout6.py, step1.sh). Role memory ~/w/.team/release-engineer/STATE.md (checklist, current).

## Done (shifts 1-2)
- Kits, driver (18:35Z), release notes 5a7787302, plants-extract fix cherry-picked (now also on next via 1212B).
- smoke 1130 s, source 323 s, debs rc 0 7483 s: ROOT identical=9; SRC 18/18 ok; NMU 7 suffixed + 2 plain; REPREPRO
  dsc + nmu rc 0, 9 entries each; DEBS bad=0. Sources: orig 702c10bae51e336351f69e990f6be62e40bc34808b3e218b7854bf049a17167b,
  debian.tar.xz cdb075be4fd3bf0f42c3840ff947cafb772be191bfc8be7e97d35e91162397f2, dsc
  c45cec90beb39ec214101de21932b1030bab0c04e197c8bf4ac92d674d7eab01.
- Step 00: six builds identical, 55/55 layout lines (scratch debs-logs/layout6.txt); libc.so.6 2193e389cbb9c2d9,
  libc.a d13de9387ccd639c in .dsc + binNMU, system + coexist (keke h/libsha.txt). INFO: the rustc-web pair differs from
  the 1.95 builds only in .rodata1 WINDOW-BIN-BYTES (37608 vs 38120 B; 12-12.2 both 37864): other toolchain.
- Step 000: rustc-web 1.96.0+dfsg1-1~deb13u1+b1 rc 0, WEB ok 9/9.
- Step 1 (keke ~/work/RELEASE-SNAPSHOT-1212C/h/*-new.txt): p1-p6 dyn/static = stock; ISO-2022-JP + UTF-7 round trips
  bytes-equal-stock; float-parse and text smoke = trixie (all lines, dyn + static); x87 hyper: libniji max 0.42 ulp
  (truth.py), stock trixie 1.58 (known, flag #9718); Go TLS 8 RESULT rc 0 (re-run after /dev/shm wipe) = 12-12.2.
- 1b aom: 22 rows, 0 differ from trixie. 1c: m33cmp 146 cells, blocking 0 (12-12.2: 72), info 56 (= base); mesa
  rtasm_execmem.c rc 0, 0 warnings, mmap64, $0x22 = stock (12-12.2: 'MAP_ANONYMOUS undeclared').
- Step 0: h2ph 2234 .ph, 0 fail perl -c; Debian perl check DEB 9/9 PASS; hc (iquote coexistence, no overlay) pass.
- Coordinator prune (#110) removed host files: cdiff list (mei ~/work/CONFIGURE-DIFF/stage2.list) rebuilt with mklist.sh
  (440 lines, sha 605ac13c; coordinator: keep it, name the 2 packages that differ from 12-12.2's set in the hand-back);
  skylake-sp kit links binutils-src, ref/p215-products.tgz, ref/u2-1127b replaced by real files (#111). cdiff, y10,
  startup215-skl set aside and re-running (attempt 2).
- A-81 hdrdiff rc 1->0, A-82 y13 debug file size, A-83 kstart/rstart spread (one commit each). Verdict 22:4xZ: 17
  recorded, NEW only steps not yet run. Standing rc-1 steps (fp, gn, drp-ref, hp4, yb10, dlcd, drp, yhc, y14) = 12-12.2.

## Open
- The branch's allowed.toml ends at A-74 + A-81..83; next has A-75..A-80 (1212B landed). Merging next into the branch
  conflicts at the file end (append/append). Ask the coordinator for the merge (precedent #67) or resolve when told.
- Which 2 packages the rebuilt cdiff list adds is unknown (no copy of the 438 list): from the new cdiff log, the
  NEW row-added lines and handoff/configure-diff/results-20261127.2 (the 11-27 run's package summary), name them.

## Next step
1. `sh <scratch>/waitnew.sh` in the background (stops on the driver's end or a failure whose rc differs from 12-12.2).
2. Verdict; triage NEW lines of cdiff (rebuilt list: harness, one A-entry per cause), y10, startup215-skl, g14b/g14bstock,
   pkgdiff, install; A-84 onwards, one commit each.
3. Staging check (keke ~/release-staging/snapshot-20261212.3 SHA256SUMS vs role kit debs, 12 names).
4. Branch gate on keke n3 (sync the branch; label rs1212c-... story-prefixed per KNOWLEDGE), then hand back.
