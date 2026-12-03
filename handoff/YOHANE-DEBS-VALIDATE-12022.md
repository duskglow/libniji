# YOHANE-DEBS-VALIDATE-12022: our snapshot validation on Yohane's own sbuild of the 12-02.2 .dsc

Branch `task/yohane-debs-validate-12022` (handoff files only; no libniji, kit-in-repo or allowed.toml change).
Snapshot head `12bd93dcea43ab2034ff3d0ab5fc464108691a91`, serial 2026-12-02.2, reference state
`~/w/.scratch/RELEASE-SNAPSHOT-1202B/st022` (our debs). This run's state `~/w/.scratch/YOHANE-DEBS-VALIDATE-12022/st`,
scripts beside it (hosts.toml, start.sh, status.sh, only.txt, the hand checks), label prefix `ydv-12022`.

## Copy (step 1)
Yohane's files were on kanon only (`/var/tmp/aqours/nijidsc/snapshot-2026-12-02.2/`; not on mei or keke): nine
debs, SHA256SUMS, build log, .buildinfo, toolchain.txt copied read-only (scp) to the scratch `yohane/`. `sha256sum -c`
9 of 9 OK; libc6 sha256 `f867837c94f7df3b384d1f263ae2d2850c583e3c1fe62708cb8bc549cef15e81` (the one Yohane gave).
Against our staged 12-02.2 debs: libc-l10n and locales byte-identical, the seven amd64 debs differ.

## How it ran (step 2): validate.py unchanged, kits as data
* Kits: mei `~/work/ydv-12022` and keke `~/work/ydv-12022`, RELEASE-SNAPSHOT-1202B's kit.sh copy of the 12-02.2 kits
  (same excludes, mismatches 0, lint 0). Role kit mei `~/work/ydv-12022-role`: the 12-02.2 role kit's tree.tgz,
  products.tgz and sha files (our tree, unchanged), our source package (the .dsc Yohane built) and Yohane's nine debs;
  new debs.sha. The relay step (unchanged) carried them to both kits.
* Hosts file: 1202B's with these kits; prev_kit = the 12-02.2 kits (our debs), so the -ref steps (yl-ref, y6r-ref,
  y13s-ref, y13v-ref, drp-ref, ...) and addstock/hdrdiff/pkgdiff compare Yohane's debs with ours directly.
* `validate.py run --prefix ydv-12022 --only <93 steps>` (`--only` drops the skipped steps from `needs`).
* Only kit edit: keke kit's stage.sh and install.sh stage into and install from `${SNAP_KIT}/staged`, not
  `~/release-staging/snapshot-20261202.2` (the real 12-02.2 release; pkgdiff still reads it as the old side).
* Skipped (21): smoke, source, debs, gate, plants, heapnode (they build or test our tree, not Yohane's debs);
  dpo600, eetwet, sig32, y20, gaimass, smoke-skl/zen1, startup-skl/zen1, startup215-skl/zen1, kstart-skl/zen1,
  rstart-skl/zen1 (each runs only our products.tgz, so it cannot see Yohane's build; start-up counts are
  compiler-only anyway).
* By hand instead of step debs' package checks (no build): `ydv-12022-debschk-1` (mei) ran debs.sh's check part
  unchanged on Yohane's debs with the head's tree: check-system, check-symbols, check (coexist) RC 0, DBG 25 of 25,
  bad=0; output identical to 1202B's debs log except package sizes.

## Findings
Verdict (02:28Z, `report-final.txt` in the scratch): `NOT-READY: <the 21 skipped steps>, yl, yl-ref, cdiff, y13`;
`steps: 91 pass, 2 fail, 21 not run; differences: 30 new, 8 recorded` (21 NEW are the skipped steps' gone-step lines;
the 8 recorded are A-2, the rwlock timing probe). Done-fail steps with the same rc as 1202B count as pass, as there
(hp4, yb9, yb10, gn, g14b, g14bstock, ystage2cmp, fp, dlcd, drp, drp-ref, yhc, y14, y14r).
* **FAIL yl (blocking) / yl-ref (advisory): a harness race, not the debs.** yl-ref's args carry no tag, so yl and
  yl-ref both use `{ram}/yl` and each `rm -rf`s it; they ran in parallel (2 s apart, about 6 s each). Here yl lost
  (`UNIT sys printf.cpp FAIL`, binary last.err); at 1202B yl-ref lost the same way (`vfprintf.cpp FAIL`, binary
  last.err). `ydv-12022-ylrerun-1` reran yl.sh unchanged: Yohane's debs twice and ours once, all `bad=0`. Fix (not
  made here): give yl-ref a third arg (`ref`) in steps.toml.
* **cdiff (configure comparison): one NEW row-removed**, `diffutils ac:.:am_cv_filesystem_timestamp_resolution`
  (12-02.2 on our debs: libniji 0.2 against 0.1/0.2, row `libniji-vs-both`; on Yohane's debs the row is gone; 12-02.1
  had none). That's automake timing the file system, not libc behaviour. No other cdiff difference.
* **Symbols and versions (ydv-12022-elfcmp-1):** 57 ELF objects on each side; exports, version definitions,
  SONAME/NEEDED/FLAGS, segments identical. The one difference: libm.so.6 (libc6 and niji6) imports
  `__stack_chk_fail@GLIBC_2.4` (new verneed on libc.so.6). Cause: their toolchain builds the compiler-runtime helpers
  stack-protected: `__umodti3` in libm.so.6, `__modti3`/`__umodti3` in libc.so.6, 16 helpers in libc.a
  (`modti3.c.o`, `umodti3.c.o`, `__divmodti4`, `__fixunsxfdi`, ...; 32 canary reads); ours have none. ld.so has no
  protected code. Ruling #9126 accepted it on a condition, which the evidence below meets.
* **Condition of #9126, by evidence (ssp-run.sh, ssp-dyn.sh):** libc.a: 0 members reference any of the 16 protected
  helpers. A static program built from their libc.a (check-symbols.sh's recipe) contains 0 canary-reading functions
  and runs rc 0. libc.so.6: no IRELATIVE relocations, no DT_INIT or init_array. The only callers of the two protected
  helpers are `civil_from_seconds`, `rule::day_of` (x2), `timefmt::resolve`, `format_float` and `strfrom`. A dynamic
  program calling those paths (gmtime/localtime with a POSIX TZ rule, strftime, printf %f/%e/%Lf/%a, strfromd/f) was
  linked for an installed system and run with the unpacked root as / (unshare -r -m chroot): rc 0, output identical to
  the same program on our debs and to the static one. The gdb run could not follow the process through the
  unshare/chroot exec-wrapper (SIGABRT at start-up), so before-main reachability in the dynamic case rests on the
  structure above, not on breakpoints.
* **Package metadata and contents:** control fields, file lists and every one of the 557 non-ELF files (headers
  included) are identical. pkgdiff, install (from the kit's own staging), roots, hdrdiff, addstock: pass.
* **Compiler-only, not chased (one line each):** package sizes, 7 amd64 rows, largest libc6-dev +279,340 bytes
  (+7.9%, static archives). Debug info: y13's loader .debug 555,608 → 565,640 (+1.8%); libc6-dbg unpacked +976,816
  (+7.0%). Code size: libc6 and libc-bin unpacked +12,288 each (largest +0.46%). Start-up counts and instruction
  counts: not measured (those steps run only our products). Layout: Yohane's build log shows D-X.188's report (tool
  3 windows against 2), as expected.
* Wall time: admitted 23:58Z; driver 00:02:58Z to 02:28Z (2h25m, cdiff the long pole); hand-back about 02:40Z.

## Decisions in force
* Coordinator #9126 (00:42Z): the stack-protected compiler-runtime helpers in Yohane's build are accepted as a
  builder-runtime difference of D-X.186's kind, on the condition (checked, below) that none is reachable before the
  thread pointer is set. The product check for it is not added here (IMPROVEMENT, spin-up).

## Not to redo
Copy, kits, the hand checks (debschk, elfcmp, ssp evidence, yl reruns).
