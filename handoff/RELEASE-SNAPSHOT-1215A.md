# RELEASE-SNAPSHOT-1215A: snapshot 2026-12-15.1 of 8d1577b29 (BIND compat names, libniji#37): handoff after shift 1

Branch `task/release-snapshot-1215a`. Snapshot head `8d1577b29689c078a36593dc4ad7c3b79bb233a5` (origin/next at start;
has NAMESER-COMPAT-IDENTIFIERS). Serial **2026-12-15.1**, previous 2026-12-14.1 (`~/w/.scratch/RELEASE-SNAPSHOT-1214A/st141`).
State `~/w/.scratch/RELEASE-SNAPSHOT-1215A/st151`; scripts in that scratch dir (status.sh, vmid.sh, waitsteps.sh,
waitstep1.sh, start.sh, layout6.py, libsha.sh, aside_step.py; 1214A's, adapted). Role memory:
~/w/.team/release-engineer/STATE.md (step-by-step results). Build role: keke ~/w/n3 (role jobs 1).

## Running
Driver started 02:40Z (`run-1.log`), alive at 04:50Z: 90 pass, 9 done-fail (standing rc-1 set: hp4 yb10 gn fp dlcd drp
drp-ref yhc y14), running plants hp2 yb9 dupval-listed g14b g14bstock cdiff ystage2 ... Gate and heapnode follow plants
on keke n3. Do not restart the driver while it is alive.

## Done (details in STATE.md)
- Kits mei/keke `~/work/snap-20261215.1`, keke `~/work/snap-20261215.1-role` (moved shiki -> scratch rk/ -> keke):
  mismatches 0, lint 0, no hc overlay. cdiff list mei 440 lines sha 605ac13c.
- bff9dd080 release notes (12-14.1 published notes; dropped DL-LAZY-UNRESOLVED, GATE-LONG-TESTS-3; 4 newer kept).
- debs rc 0 3593 s: identical=9, SRC 18/18, NMU 7+2, REPREPRO dsc+nmu rc 0 9 entries, DBG 25/25; rustc-web 1.96 9/9.
  Sources: orig 4ffa509ba12a217f263451d968a91143e177ca584a41e1154ba8891f3507c6d8, debian.tar
  f1c260ee3b2188a6633e565d64913d49eae2fac390f85fe4b83ec369c75f4ba0, dsc 0ac3747889ed532703ff20b160885ef1f749336100816c46f4abf3f0b22ca734.
- Step 00: six builds + web pair 55/55 identical; libc.so.6 11180f029c3d29e6, libc.a 60c0c0a4b2fd3959 (.dsc, nmu, both flavours).
- Steps 0/1/1b/1c/1d/1e/1f on keke (h/*-new.txt; scratch s1/): every output = 12-14.1's but deb names. New 1f probe
  h/nameser/ (nameser.sh, state.cc, consts.c): 0 of 7 rows differ from stock ('ok 8'); 12-14.1 debs 4 of 7 (catches #37).

## Triage to do (exact next step): four allowed.toml entries, one commit each, next free A-93
1. A-93 zen1 libniji start-up (steps startup|kstart|rstart-zen1), like A-89: startup min pie0 114802 -> 114779 (faults 44 -> 45),
   pie3 175257 -> 175182, time 122756 -> 122736 (faults 47 -> 49); kstart pie0 114770 -> 114747 (44 -> 45), pie3 175210 -> 175135,
   time 122724 -> 122704 (47 -> 49); rstart pie0 114770 -> 114747, res0 174051 -> 173870 (48 -> 49). Syscalls 29/59/29 unchanged.
   p234 (= 12-14.1 products) at exactly 12-14.1's p235 values, glibc mins exact: the libraries. Start-up-reachable changes:
   crates/ld (reloc.rs DL-LAZY-START-COST, start.rs, elf.rs), boundary/ld (entry, link, state, trusted, exec_stack), new
   crates/trust (LOADER-FILES-TRUST-4), core/src/time.rs (zone report; likely the time row's +2 faults). Not bisected.
2. A-94 zen1 reference spread (A-90 class): rstart-zen1 glibc pie0 median 100858 -> 100857, min 100857 unchanged.
3. A-95 skl libniji start-up (startup|kstart|rstart-skl), same deltas: startup pie0 114996 -> 114973 (44 -> 45), pie3
   175490 -> 175415, time 122921 -> 122901 (46 -> 48); kstart pie0 114958 -> 114935, pie3 175413 -> 175338, time 122883 -> 122863
   (46 -> 48); rstart pie0 114958 -> 114935, res0 174427 -> 174246 (48 -> 49). Syscalls 30/60/30/43; p234 + glibc exact.
4. A-96 y13 loader debug file 614944 -> 636704 bytes (ld.so changed; A-17/21/40/92 class).
Use A-89..A-92 (tools/snapshot/allowed.toml) as templates: regex text keyed on both runs' values, serial '^2026-12-15\.1$'.
Then post one team finding to the coordinator: dynamic start -20..-181 instr but +1 fault (pie0, res0) and +2 (time) per
start on both CPU classes, deterministic (faults min = max). Then: vmid.sh for any further NEW; wait gate/plants/heapnode,
hc, cdiff, g14b; staging check (keke snapshot-20261215.1 vs role kit debs, 12 names); branch gate b1 on keke n3 after the
role steps (sync_role.sh --story RELEASE-SNAPSHOT-1215A --base origin/next); final verdict; report json; hand-back.
INFO for the report: lazy runpath row (team #148) now refuses with a clear 'not libniji's C library' message.
