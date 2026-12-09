# RELEASE-SNAPSHOT-1209C: snapshot 2026-12-09.2 of e0eb6cee9 (x87 hyperbolics, ls -l heap) - shift 1 record (13:56Z)

Branch `task/release-snapshot-1209c`. Snapshot head `e0eb6cee94f1cbf8c6baef1532e2649fce2d91b6` (origin/next at start,
commit date 12-09 11:43Z -> serial **2026-12-09.2**; no 12-09.2 labels/kits existed on mei, keke, shiki). Prev
`~/w/.scratch/RELEASE-SNAPSHOT-1209B/st091`. State `~/w/.scratch/RELEASE-SNAPSHOT-1209C/st092` (= $S). Scripts in $S:
kit.sh lint.sh hosts.toml start.sh status.sh waitsteps.sh aside.py allow.py insert_notes.py probes/ float/.
Next free A-id **A-59** (highest anywhere A-58, on 1209B's branch only; A-53..A-58 are all scoped to serial 12-09.1).

## Decisions in force
- Build role = shiki `~/w/sh3` (given in the prompt; reprepro and rustc 1.95.0 present; .synced head e0eb6cee9).
  Role kit copied from mei's 12-09.1 role kit (kit.sh excludes) via $S/rolekit-prev to shiki
  `~/work/snap-20261209.1-role`; no role script reads SNAP_PREV_KIT. Kits: shiki `~/work/snap-20261209.2-role`,
  mei `~/work/snap-20261209.2`, keke `~/work/snap-20261209.2`; mismatches 0, lint 0 (forbid 419a9314d, cd0fe2543).
- Driver started 12:19Z by $S/start.sh (detached), all steps, default labels snap-20261209-2-*.
- Release notes: 78e29f526 reproduces 1209B's cce9aa8d8 (12-08.2 notes + 8 fragment drops; byte-identical, because
  1209B's branch is not on next yet), 434900ce4 adds the 12-09.1 notes and drops STRTOD-PARSE-CORE, DL-NAMESPACES,
  DL-NAMESPACES-2, LOADER-SMALL-PARITY, TIME-TZ-FOLLOWUPS; kept BENCH-COMPARE-LIBC (undescribed) and
  LIBM-LD-HEADS-ON-CORES (newer). ~/work/release-notes-pending emptied (file kept in $S). Pushed.
- COORDINATOR RULING #9718 (12:25Z): x87 hyperbolic lines are judged against the EXACT value (float/truth.py,
  Python decimal 100 digits): BLOCKED if libniji > 1 ulp from exact, or errno/special value differs from stock; the
  distance to stock (float/ulp.py) is information only. Do not report the old "1 ulp of stock" rule.
- Probe harness fixed (team post #56): niji builds use `-B$LIB/ -L$LIB` and root links lib, lib64; the static link
  now uses libniji's libc.a/libm.a (trace printed). 1208A-1209B static probe results had used the host libc.a.

## Results so far
- smoke pass 801 s, source pass 177 s, debs PASS 4522 s (shiki), relay pass. debs lines: $S/handback-debs.txt:
  ROOT identical=9 (.dsc build vs build.sh, clean offline trixie root); SRC 18 of 18 ok (Source/Version per deb:
  dsc 2.39+niji20261209.2-1, niji6* 0.0~snapshot20261209.2+e0eb6cee94f1; nmu +0yohane1 on arch debs, all-debs
  libc-l10n/locales unchanged); REPREPRO dsc->unstable rc 0 and nmu->excalibur rc 0, 9 entries each; NMU rc 0 debs=9;
  WEB rustc-web/cargo-web 1.96.0+dfsg1-1~deb13u1+b1, dpkg-buildpackage rc 0, 9 of 9 pass; check PASS x3.
- Source sha256: .dsc f27afbcc5e496f31b6789842c7caa5db19ef63516210180eccf9a67e9db197af, orig
  d4b7c91ce9ef26209866f1e6146ad9087fadf7cd0c3a11e48d95b9777832722d, debian
  0a5400920bb0b2995df7c76caff0e24660e4a5068bfd5260f4ca0797308cf586.
- Baselines on 12-09.1 debs (mei ~/work/RELEASE-SNAPSHOT-1209C, fixed harness): p1-p6 9/9 ok dyn+static = stock;
  float smoke 28/28 = trixie dyn+static; hyperbolic: libniji correctly rounded on all 34 lines (truth.py), stock up
  to -1.580 ulp (tanhl 0.5L).

## Exact next steps
1. Probes on the NEW system debs (shiki `~/work/snap-20261209.2-role/debs/system/`; copy the 7 debs to mei
   `~/work/RELEASE-SNAPSHOT-1209C/debs-new/` via $S): on mei in ~/work/RELEASE-SNAPSHOT-1209C:
   `sh probes/probes.sh debs-new /mnt/zram/claude/rs1209c-probes-new probes/src > probes-new.txt; python3 -I
   probes/cmp.py probes-new.txt`; `sh probes/iconv.sh debs-new /mnt/zram/claude/rs1209c-iconv-new > iconv-new.txt`;
   `sh float/float.sh debs-new trixie-deb/libc6_2.41-12+deb13u5_amd64.deb /mnt/zram/claude/rs1209c-float-new
   float/p7_float_parse.c`; hyperbolic: same with float/p8_x87_hyper.c and `-lm`, then `python3 -I float/ulp.py
   <W>/out.trixie <W>/out.niji-dyn <W>/out.niji-static` and `python3 -I float/truth.py <W>/out.trixie
   <W>/out.niji-dyn <W>/out.niji-static` (judge per ruling #9718; acoshl(1.0L) exact 0; domain-edge lines: errno
   and -nan must equal stock).
2. Wait for the driver (`sh $S/waitsteps.sh <steps>` in background; status.sh). `validate.py verdict --state st092`
   (run from the worktree), triage only FAIL/NEW lines; NEW explained -> allowed.toml entry, one commit each, A-59 on,
   serial '^2026-12-09\.2$' (copy 1209B's A-5x style: `git show origin/task/release-snapshot-1209b:tools/snapshot/allowed.toml`).
3. cdiff (~2.3 h on mei, started ~13:54Z): check `cdiff: RESULT rerun=.. kept=..` vs 12-09.1 (rerun=1 kept=25).
4. Staging: the driver's `stage` step stages keke ~/release-staging/snapshot-20261209.2/; verify its SHA256SUMS
   against shiki role kit debs (12 files), `sha256sum -c`.
5. Branch gate on shiki ~/w/sh3 after cdiff (label release-snapshot-1209c-gate; no plants: data-only branch),
   precheck, report json, handback-check, hand-back (format in the brief; JOBS: the gate label).
- Wall/calls so far: start 12:14Z; ~95 calls in shift 1. 1209B: 3h57m, ~145 calls.
