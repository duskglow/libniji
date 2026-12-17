# RELEASE-SNAPSHOT-1217A: snapshot 2026-12-17.1 of f21d64706 (WIP, shift 1 ended ~06:20Z)

Branch `task/release-snapshot-1217a`. Snapshot head `f21d64706d34e366e7a7eaf15191be263ef4df4d` (origin/next at start, commit date
12-17 04:20Z; 1216B landed; has TIME-VDSO-NO-PRCTL-2, TRUST-OVERFLOWUID-LAZY, TRUST-UIDMAP-REFUSAL-ONCE, TRUST-LOADER-OWNER-UNKNOWN-2,
HEAP-PARK-RELEASE-7, LOCALE-LAZY-CTYPE-3, CATALOG-MAP-FALLBACK-2). Serial **2026-12-17.1**, prev 2026-12-16.2
(`~/w/.scratch/RELEASE-SNAPSHOT-1216B/st162`). State `~/w/.scratch/RELEASE-SNAPSHOT-1217A/st171`; scripts in that scratch dir (1216B's,
repointed: start.sh status.sh waitsteps.sh vmid.sh aside_step.py waitgai.sh waitstep1.sh layout6.py libsha.sh newfails.py stagecmp.py).
Build role **keke ~/w/n1** (synced f21d64706, --base origin/next). Role memory ~/w/.team/release-engineer/STATE.md has the same checklist.
Next free A-id: A-113.

## Done (shift 1)
- Kits: role keke ~/work/snap-20261217.1-role (moved shiki -> scratch rk/ -> keke), mei/keke ~/work/snap-20261217.1: mismatches 0,
  lint 0 (forbid 73f10066a 9238849f6), NO hc overlay. cdiff list mei 440 lines sha 605ac13c. Driver started 04:54Z (run-1.log).
- Release notes 8af369335 (pushed): 12-16.2 published notes inserted; dropped the 4 fragments that section describes; pending dir emptied.
- smoke rc 0 969 s, source rc 0 310 s, debs rc 0 3435 s: ROOT identical=9; SRC 18/18; NMU 7 suffixed +0yohane1 + 2 plain (_all);
  REPREPRO dsc (unstable) + nmu (excalibur) rc 0, 9 entries each; DBG 25/25 (26 .debug); WEB 9 of 9 rustc-web debs pass (step 000).
  Sources: orig 3d48c65403643b6f60024f98270ea1ce9aa8c90405a3065df654da1d476fca3c, debian.tar
  a2eb3f98e5ee07cbca6ac57139fd5192342e29810cdd9195d02806adab5c6e9f, dsc ba37dbedd0fb5992b2843142c82376e8e75e432a25898b988ceb44555ce654ef.
- 1k(a) PASS: ref-{system,coexist}.log `string tables in RELRO hold 206 relocated words, bound 206` and `RELRO spans 4 pages ... bound 4`;
  0 `layout ratchet not enforced` lines; rc 0.
- 1k(b): ruling #13352 YES (as #13154: proof only, Yohane archive as Build-Depends source, delete output after recording rc, guard lines,
  toolchain). Root stage4-niji-20261216.2.tar.zst sha c7868fdb42f7b34b.. (kanon -> scratch y4/ -> keke y4/). Job
  `release-snapshot-1217a-ybuild` started ~06:17Z on keke (`sh y4/ybuild.sh y4/src`, output y4/ybuild.out; sbuild log y4/sbuild.log).
  firefox-esr is not in the root: 1j(c) not run.
- New probes (keke ~/work/RELEASE-SNAPSHOT-1217A/h/rows/{prctlclk.c,ovf.c,heap8.c,trace.sh}, copies in scratch h-new/rows/), appended to
  h/step1.sh (writes h/trace-<tag>.txt). Baseline on 12-16.2 debs (h/trace-base162.txt):
  1m: niji makes 1 prctl inside the counted region (file-zone localtime/mktime; the clock calls alone make none even on 12-16.2), kill
  filter rc 159 vs stock 0 = catches #44 item 2. 1n: under `unshare -r` niji opened overflowuid 2x and uid_map 2x per process (stock 0),
  refused ones too = catches item 4. Both zones read as UTC on niji when either open is refused (stock uses the zone): D-X.1007/1008
  design, report INFORMATIONAL. 1p: Private_Dirty after joins niji 12-16.2 ~6212 kB, stock ~2830 kB (Zen 1).

## Exact next steps
1. Driver: `sh status.sh`; waitgai.sh is in the background of shift 1 (it dies with the shift: re-run it in the background:
   `sh waitgai.sh > waitgai.out`, timeout 7200000) - it restores the zen1 kit tree after gaimass (KNOWLEDGE 1215B).
2. Step 00: fetch role kit debs/root/{dpkg-buildpackage.log,-nmu.log,ref-system.log,ref-coexist.log} and debs/web/dpkg-buildpackage.log
   into separate dirs; `python3 layout6.py ...` (KNOWLEDGE 1212B); libsha.sh on keke over the role kit debs.
3. Step 1: copy the 3 system debs (libc6, libc6-dev, libc-bin from ~/work/snap-20261217.1-role/debs/system) to
   ~/work/RELEASE-SNAPSHOT-1217A/debs171-system; on keke `cd ~/work/RELEASE-SNAPSHOT-1217A/h; setsid nohup sh step1.sh
   ~/work/RELEASE-SNAPSHOT-1217A/debs171-system new > step1-new.log 2>&1 < /dev/null &`; compare with 1216B's outputs (keke
   ~/work/RELEASE-SNAPSHOT-1216B/h/*-new.txt) ignoring src/debs lines; trace-new.txt against trace-base162.txt (1m prctl-in-calls 0 and
   SAME, 1n each count <= 1, 1p after_joins <= 12-16.2's). hyper: float/ulp.py + truth.py; aomcmp.py in 1212B scratch harness.
4. 1o: after the role steps (plants, gate, heapnode) end, on keke n1: jobrun release-snapshot-1217a-ou test -- cargo test -p <crates/core
   package> --test overflow_uid (no black-box secure mode without sudo/setuid; say so).
5. Then as 1216B: classify NEW lines (A-113..), staging check, branch gate b1 on n1 after role steps, cdiff, verdict, records commit.
