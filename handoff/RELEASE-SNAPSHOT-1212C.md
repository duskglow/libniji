# RELEASE-SNAPSHOT-1212C: snapshot 2026-12-12.3 of e7228f225 (libniji#33, mesa MAP_ANON): final, shift 3

Branch `task/release-snapshot-1212c`. Snapshot head `e7228f2254acb18f54266b92a952661959e294d4` (origin/next at start;
has 458f0910e HEADERS-MAP-ANON), serial **2026-12-12.3**, previous 2026-12-12.2 (`~/w/.scratch/RELEASE-SNAPSHOT-1212B/st122`).
State `~/w/.scratch/RELEASE-SNAPSHOT-1212C/st123`; final verdict `verdict-final.txt` in that scratch dir. Role memory
~/w/.team/release-engineer/ (STATE.md, KNOWLEDGE.md current).

## Result: SNAPSHOT-READY e7228f2254acb18f54266b92a952661959e294d4
- Verdict: 113 pass, 1 fail (advisory hdrdiff rc 1 -> 0, recorded A-81), 0 new, 22 recorded (A-2 x4, A-33 x1 cdiff timing
  rows; A-81 x1; A-82 x2; A-83 x14). Driver 18:35Z -> 00:01Z.
- debs (Zen 1 build role, 7483 s): ROOT identical=9; SRC 18/18 ok; binNMU 7 suffixed `+0yohane1` + 2 arch-all plain;
  REPREPRO dsc (unstable) and nmu (excalibur) include rc 0, 9 entries each. Six product builds identical on 55/55
  layout lines; libc.so.6 2193e389cbb9c2d9 and libc.a d13de9387ccd639c equal in .dsc + build.sh, system + coexist.
- rustc-web 1.96.0+dfsg1-1~deb13u1+b1: dpkg-buildpackage rc 0, 9/9 debs pass the product check.
- Sources: orig 702c10bae51e336351f69e990f6be62e40bc34808b3e218b7854bf049a17167b, debian.tar.xz
  cdb075be4fd3bf0f42c3840ff947cafb772be191bfc8be7e97d35e91162397f2, dsc c45cec90beb39ec214101de21932b1030bab0c04e197c8bf4ac92d674d7eab01.
- Steps 0/1/1b/1c all pass (shift 2; see STATE.md): h2ph 2234 .ph 0 fail, Debian perl 9/9, iquote pass; p1-p6, iconv,
  float, text = stock; x87 libniji 0.42 ulp (stock 1.58); Go TLS 8/8; aom 22 rows 0 differ; mesa matrix 146 cells 0
  blocking, rtasm_execmem.c rc 0 (12-12.2: 'MAP_ANONYMOUS undeclared').
- cdiff attempt 2 (rebuilt list, 7501 s): TOTAL packages=437 probes=183029 noisy=2 differing=101 (12-12.2: 437 / 183029 /
  7 / 96); RESULT rerun=1 rerun-kept=25 rerun-dropped=0; no NEW row.
- Staging keke ~/release-staging/snapshot-20261212.3: 12/12 SHA256SUMS equal the role kit's debs and sources.
- Branch gate release-snapshot-1212c-gate-b1 (keke n3, at 7240a61be) rc 0: 14 passed, 0 SKIPPED. Later commits are
  handoff/ only. No plants: the branch diff against next is data and prose only (allowed.toml A-81..A-83, release notes).

## Decisions in force
- Merge of origin/next a9905c0ed (coordinator yes, #116): allowed.toml keeps both blocks, next's A-75..A-80 first;
  83 entries, unique ids (resolve_allowed.py in scratch).
- cdiff package list rebuilt (coordinator #110: keep). Against the 11-27 run's 438 names: the same 438 names; the 2
  added lines are second versions of listed packages: exim4 4.98.2-1+deb13u6 (besides +deb13u5) and shadow
  1:4.17.4-2+deb13u1 (besides 1:4.17.4-2). 20 other versions moved (Aqours' devuan/security rebuilds:
  scratch cdlist/vs1127-*.pv). TOTAL packages stays 437.
- Kit repairs after the coordinator prune (#111, kept): binutils-src/binutils-2.44 (y10's 8 ld test members from
  binutils_2.44.orig.tar.xz, sha256 c41a0272.. per binutils_2.44-3.dsc), ref/p215-products.tgz (sha256
  6cd0a854b10a3ae6a7804102c982decfac2ea3d11e1db89e490e724b925e758c), ref/u2-1127b (7006 files) as real files.

## Not to redo
Everything above. The snapshot is staged; the coordinator publishes the tag and tells Yohane.

## Next step
None in this run (handed back COMPLETE). Next snapshot: lint forbid heads e7228f225 and a9379f1d3; check
`wc -l ~/work/CONFIGURE-DIFF/stage2.list` on the skylake-sp host and `find <kit> -xtype l` before start (owe #597).
