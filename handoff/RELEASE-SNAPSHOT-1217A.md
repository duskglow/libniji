# RELEASE-SNAPSHOT-1217A: snapshot 2026-12-17.1 of f21d64706 (DONE: SNAPSHOT-READY, shift 3)

Branch `task/release-snapshot-1217a`. Snapshot head `f21d64706d34e366e7a7eaf15191be263ef4df4d` (origin/next at start, commit date
12-17 04:20Z). Serial **2026-12-17.1**, prev 2026-12-16.2 (`~/w/.scratch/RELEASE-SNAPSHOT-1216B/st162`). State
`~/w/.scratch/RELEASE-SNAPSHOT-1217A/st171`. Build role **keke ~/w/n1** (target on tmpfs /srv/ramtarget). Next free A-id: **A-118**.

## Verdict
`SNAPSHOT-READY f21d64706d34e366e7a7eaf15191be263ef4df4d`; steps 113 pass, 1 fail (heapnode, advisory), 0 not run; 0 new, 41 recorded.
FAIL line: `FAIL advisory heapnode: rc=101, wanted == 0 (previous)`: explained, recorded A-117, coordinator accepted it as not
blocking (#13355). No NEW lines. Driver wall 9253 s (2 h 34 min; 12-16.2: 11127 s), job time 44018 s (12-16.2: 45753 s).

## Results (all steps)
- Sources: orig 3d48c65403643b6f60024f98270ea1ce9aa8c90405a3065df654da1d476fca3c, debian.tar
  a2eb3f98e5ee07cbca6ac57139fd5192342e29810cdd9195d02806adab5c6e9f, dsc ba37dbedd0fb5992b2843142c82376e8e75e432a25898b988ceb44555ce654ef.
- debs rc 0 3435 s: identical=9 (dsc vs build.sh), SRC 18/18 Source/Version, NMU 7+2, REPREPRO 9+9, DBG 25/25; rustc-web 1.96 9/9.
- 00: six builds + web pair 56/56 layout lines identical; libc.so.6 1e4a4bd1cca1b1e8, libc.a 555b534505fe2419 equal in dsc + nmu,
  system + coexist (keke ~/work/RELEASE-SNAPSHOT-1217A/libsha.txt).
- 0: h2ph 2234 .ph 0 fail, DEB 9/9; hc (iquote, header checks from the tree) pass; gotls cgoc 5/5.
- 1 (keke h/, step1 tag new vs 12-16.2): p1-p6 dyn=static=stock, iconv 2/2, float/text/scipy/mtable = trixie, hyper truth niji 0.42
  stock 1.58; aomcmp 22/0; auxinfo 11 rows 0 blocking (bindgen not installed: aux-info is the bar); lazy 0/8; nameser 7/7; nsx 33/0
  (6 better); statx 10/10; kcopy 20/20; usem 7/7; tid 3/3 (1j(c) not run: no firefox-esr in the root or on build hosts); gattr 5/5;
  mesa rc 0 0 warn, m33 146 cells 0 blocking.
- 1k(a) PASS: 206 words bound 206, RELRO 4 bound 4, 0 WARNING. 1k(b) PASS (ruling #13352, Yohane archive as Build-Depends source, proof
  only, output deleted): sbuild rc 0, Status successful, Build-Time 3414 s; rustc/cargo 1.95.0+dfsg1-2~ystage0yohane1+0yohane1,
  libllvm21 1:21.1.8-15yohane1+0yohane1, gcc-14 14.2.0-19yohane1+0yohane1, binutils 2.44-3+0yohane1, root libc 12-16.2; RELRO 4 pages
  bound 4 (x4); string tables 218 words bound 206 -> 2 WARNING report lines (system, coexist), build went on. Evidence scratch evidence-1k/.
- 1m PASS (prctl 0 in the clock/zone calls, kill mode rc 0 = stock). 1n PASS (N1/N2 0 opens, refused overflowuid 1, refused uid_map 1).
- 1o PASS with the story's own test at the head (no black-box AT_SECURE without sudo/setuid): keke n1 job release-snapshot-1217a-ou,
  `cargo test -p niji --test overflow_uid` 8/8 incl. overflow_loader_failed_read_admits_nothing(_in_userns).
- 1p: after joins niji 3312-3324 kB, 12-16.2 5176-5244, stock 2676-2796 (Zen 1): below 12-16.2, PASS.
- cdiff rc 0: 437 pkgs, differing 85 -> 81 (4 rwlock waitqueue rows gone, A-2), rerun kept 7, no NODATA. newfails: heapnode only.
- A-113 zen1 start-up, A-114 skl start-up (-670 instr, pie0 -1, pie3 -3, res0 -1 faults), A-115 skl kstart glibc median spread,
  A-116 y13 (ld.so 4a9e3761 -> bf13d96d), A-117 heapnode rc (team #169).
- Staging keke ~/release-staging/snapshot-20261217.1: sha256sum -c 12/12 OK = role kit.
- Release notes 8af369335.

## heapnode (closed)
The footprint test counts page-cache text of a tmpfs / not-yet-written-back binary as Private_Dirty. Same host, test's own link
(h/rows/fp2.sh fp3.sh fp4.sh): fresh 12-16.2 564-568 kB, 12-17.1 624-632 (+64 kB, all r-xp text: 384 -> 448 kB, one fault-around
window); after `sync` both 44-52 kB dirty. Known-red #169 to next-keeper (test fix: sum writable/anon Private_Dirty).

## Gate
b1 release-snapshot-1217a-gate-b1 (keke n1, fe196971d): rc 1, 14/14 tests passed but cargo xtask static lab-names failed (A-117 named
build hosts). Fixed in d0fd90155 (CPU class wording). b2 release-snapshot-1217a-gate-b2 on keke n1 at the records head (this commit).

## Not done / optional
None of the NEEDED steps is open. Optional: ybuild.sh should grep the .build file itself (KNOWLEDGE).
