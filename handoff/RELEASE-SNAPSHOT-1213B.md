# RELEASE-SNAPSHOT-1213B: snapshot 2026-12-13.1 of 451aaee3d (typedef spelling, libniji#35): shift 1 handoff

Branch `task/release-snapshot-1213b`. Snapshot head `451aaee3dc31dc2c8fd4494f0928ea069343df09` (origin/next at start;
has 87c2617c8 HEADERS-TYPEDEF-SPELLING-2), serial **2026-12-13.1**, previous 2026-12-12.4
(`~/w/.scratch/RELEASE-SNAPSHOT-1213A/st124`). State `~/w/.scratch/RELEASE-SNAPSHOT-1213B/st131`; scripts there
(status.sh, waitsteps.sh, waitstep1.sh, aside_step.py, layout6.py, layoutlines.py, start.sh). Role memory
~/w/.team/release-engineer/STATE.md has the same checklist.

## Setup
- Build role shiki ~/w/sh3 (synced 451aaee3d, base origin/next), hosts.toml role class on shiki, jobs = 1. Kits
  mismatches 0, lint 0, no hc overlay: mei snap-20261213.1 (skylake-sp), keke snap-20261213.1 (zen1), shiki
  snap-20261213.1-role (12-12.4 role kit moved mei -> agent -> shiki). cdiff list 440 lines sha 605ac13c.
- Driver started 07:41Z (`validate.py run ... --serial 2026-12-13.1 --prev <1213A st124>`, run-1.log).

## Commits
- d67fece4c: 12-12.4 published notes inserted; dropped BENCH-COMPARE-LIBC, HEADERS-ALIAS-KERNEL-SPELLING,
  MEMSTREAM-READ-BACK, WRITERS-VERITY-2; kept the 5 newer fragments. ~/work/release-notes-pending emptied.
- 9f0328485: A-84 hdrdiff rc 0 -> 1 (only removal __NIJI_D_struct_sysinfo, HEADERS-KERNEL-PAIR-PARITY). Next free: A-85.

## Results so far
- debs rc 0 3781 s: ROOT identical=9, SRC 18/18, NMU suffixed 7 + plain 2, REPREPRO dsc (unstable) + nmu (excalibur)
  rc 0, 9 entries each, DBG 25/25. Sources: orig 882a0e399e61eb32..., debian.tar.xz 774dcbd737ca9061...,
  dsc 113c632c6fbbc090... (full sha in st131/evidence/debs/log).
- 000 rustc-web 1.96.0+dfsg1-1~deb13u1+b1: rc 0, 9/9 WEB ok.
- 00 six builds identical on 55/55 layout lines, rustc-web pair identical too. 54 -> 55 = 'WARN near the edge' for
  window bin 0 (headroom 568), INFO. libc.so.6 c272cbdf6a19581c, libc.a bc52b2c937b3cef1 in .dsc + nmu, both flavours.
- 1/1b/1c/1d (keke ~/work/RELEASE-SNAPSHOT-1213B/h, tag new): all pass, details in STATE.md. 1d(a) aux-info 11/11
  rows = both stock (12-12.4: 11/11 differ). 1d(b) bindgen: not installed on any build host; my run of an
  apt-downloaded bindgen (no root) on keke was REFUSED: command `rsync -a .../h1d/ keke:work/RELEASE-SNAPSHOT-1213B/h/auxinfo/
  && ssh keke 'cd ~/work/RELEASE-SNAPSHOT-1213B/h && cp /dev/shm/claude/rs1213b-bindgen/dl/bindgen_0.66.1-4_amd64.deb
  trixie-deb/ && sh auxinfo/bindgen.sh ...'`. Step stopped, deb removed; (a) is the bar.
- 0: h2ph 2234 .ph 0 fail, DEB 9/9; Go TLS 8/8. hc pending (driver step).
- verdict mid: hdrdiff recorded by A-84; kstart/rstart-zen1 1-3 instr median moves with unchanged min (spread pattern,
  A-16/19/36/38/43 class) on glibc AND libniji rows: needs an A-entry if still NEW at the end.

## Exact next step
1. Background waiter `waitsteps.sh gate plants heapnode stage hc` was running (it dies with the shift; restart it).
2. When the role steps end: branch gate on shiki sh3 (sync_role.sh --story RELEASE-SNAPSHOT-1213B --base origin/next
   <wt> shiki sh3, then jobrun release-snapshot-1213b-gate-b1 gate -- ~/bin/gate 16G cargo xtask affected --run).
3. Triage each NEW line (verdict), A-85.. one commit each; check staging keke ~/release-staging/snapshot-20261213.1
   against shiki role kit debs; cdiff last (~2 h on mei). Final verdict, handoff, report json, hand-back.
