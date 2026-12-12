# RELEASE-SNAPSHOT-1212B: snapshot 2026-12-12.2 of a9379f1d3 (shift 1 handoff)

Branch `task/release-snapshot-1212b` (no code commits; this note only). Snapshot head
`a9379f1d352aa07b4d6aa54f5d6a0d62c7c6dfc0` (origin/next at start), serial **2026-12-12.2** (12-12.1 = 1212A's blocked
run), previous 2026-12-11.1 (`~/w/.scratch/RELEASE-SNAPSHOT-1211A/st111`). State `~/w/.scratch/RELEASE-SNAPSHOT-1212B/st122`;
scripts in that scratch dir (start.sh, status.sh, waitsteps.sh, aside_step.py, layout6.py, gains.py, harness/).
Role memory: ~/w/.team/release-engineer/STATE.md (current).

## Done (do not redo)
- Kits, mismatches 0, lint 0, NO hc overlay: mei ~/work/snap-20261212.2 (skylake-sp), keke ~/work/snap-20261212.2
  (zen1), keke ~/work/snap-20261212.2-role (role kit, moved shiki -> scratch -> keke). Build role keke ~/w/n3 at a9379f1d3.
- Driver started 13:48Z (`sh status.sh` shows it). smoke rc 0 (1016 s), source rc 0 (271 s), debs rc 0 (6570 s, keke).
- debs (blocking checks): ROOT identical=9 (9/9 .dsc debs byte-identical to build.sh); SRC 18/18 ok; NMU suffixed=7
  plain=2; REPREPRO dsc (unstable) and nmu (excalibur) include rc 0, 9 entries each; rustc-web 1.96.0+dfsg1-1~deb13u1+b1:
  dpkg-buildpackage rc 0, 9 of 9 pass the product check (team #72 fixed). Sources: .dsc 1dac1e0f87d8cd51..,
  orig.tar.xz 0d1d7d60df3ccba2.., debian.tar.xz 53cf639989c9746b.. (full sums: st122/evidence/debs/log lines 1-3).
  30 `readelf: Unable to find program interpreter name` lines in check-system: same count at 12-11.1 (standing).
- Step 00 (team #71): layout6.py over the 6 product builds + the rustc-web pair (scratch debs-logs/, web/): all
  identical on 55 layout lines per build (system and coexist). libc.a 0843c78bc1ee3ab1.. and libc.so.6
  5b0869620c5f3235.. are the same in .dsc and binNMU debs of both flavours (libsha.txt). Reproducible: PASS.
- Release notes: nothing pending (dir empty; 1212A's 8a4bfd29e on next; no snapshot published since 12-11.1).
- Probe harness on keke ~/work/RELEASE-SNAPSHOT-1212B; baseline on 12-11.1 debs done (= 1212A's except stock atanhl,
  CPU class). Step 1b aom matrix (aom/aom.sh, aomcmp.py; niji vs host 2.39 vs trixie 2.41): on 12-11.1 debs 2 of 22
  rows differ from trixie (the -std=c99 -D_LARGEFILE_SOURCE rows): the probe catches #32.
- Gains of landed stories: scratch gains.txt (a1f8db999..a9379f1d3).

## Running at hand-over
- Driver (gate, plants, heapnode, relay and the 107 waiting steps).
- keke step1.sh (detached, started ~16:05Z): run-probes new, aom new, h2ph new; ends with ~/work/RELEASE-SNAPSHOT-1212B/step1.done.

## Next step
1. When step1.done exists: compare `*-new.txt` with `*-base111.txt` (probes, iconv, float, hyper, text, gotls; scratch
   probe-results/keke/ has the baselines); `python3 -I harness/aom/aomcmp.py aom-new.txt` must say differ-from-trixie 0;
   h2ph-new-summary.txt: 0 fail perl -c, DEB 9/9. Run truth.py next to ulp.py for hyper (KNOWLEDGE).
2. Wait for the driver (waitsteps.sh in the background; restart at the 2 h limit); hc step = step 0's iquote/h2ph
   values check from the tree (no overlay). Then `validate.py verdict`, classify FAIL/NEW (A-75 is the next free A-id),
   cdiff, staging (keke ~/release-staging/snapshot-20261212.2), branch gate on keke n3 after the role steps end.
