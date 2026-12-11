# RELEASE-SNAPSHOT-1211A: snapshot 2026-12-11.1 of a1f8db999 (h2ph #31, 12-10 start-up and loader gains) - IN PROGRESS

Branch `task/release-snapshot-1211a`. Snapshot head `a1f8db99918a22a88463f6a7aecaeb42b14ac9c5` (origin/next at start,
commit date 12-11 03:28Z), serial **2026-12-11.1**, previous 2026-12-10.2 (`~/w/.scratch/RELEASE-SNAPSHOT-1210B/st102`;
1210B's branch is not on next). State `~/w/.scratch/RELEASE-SNAPSHOT-1211A/st111`; scripts in that scratch dir
(start.sh, status.sh, waitsteps.sh, aside_step.py, loaderkit.sh, run-probes.sh, h2ph/). Role STATE.md has every step.

## Done (shift 1, 05:05-07:55Z)
- Kits (mismatches 0, lint 0; forbid 0f20730ba, ff1a0bf92): mei ~/work/snap-20261211.1 (skylake-sp), keke
  ~/work/snap-20261211.1 (zen1), keke + mei ~/work/snap-20261211.1-role.
- SNAPSHOT-KIT-LOADER-PROOF kit change (scratch loaderkit.sh) in both start-up kits: execcount.c from the head; every
  libniji row passes `--loader "$LD"`; the counted stdout is captured and the COUNT line printed after it (the proof line
  goes to stderr and would otherwise split the COUNT line). Tested on keke: proof line, COUNT shape unchanged, refusal rc 7.
- Release notes: 8e637865a (1210B's 12-10.1 notes, cherry-picked unchanged) and 2bd70769b (12-10.2 notes; dropped
  GO-TLS-EMPTY-IMAGE, LIBM-POWL-ON-CORES, REPEAT-BUILD-ONCE). The pending dir is empty.
- smoke rc 0 (1323 s), source rc 0 (299 s) on keke r1.
- h2ph harness (keke ~/work/RELEASE-SNAPSHOT-1211A/h2ph; `sh h2ph.sh NAME <libc6-dev deb>|stock`): a trixie mmdebstrap
  root; Debian h2ph -r -l over all of /usr/include with `perl -c` on each file; Debian perl's headers/fixheaders/check-require
  replay. Stock: 1 fail of 2466 (bits/wchar.ph, stock's own), DEB 9/9. 12-10.2: 4 fail of 2234 (prctl, rseq, socket,
  stat), DEB FAIL sys/socket.ph (= #31).
- Probes + Go TLS baseline on the 12-10.2 debs (`run-probes.sh DEBDIR TAG` on keke): equal to 1210B's results; gotls 8/8 rc 0.
- debs: per the coordinator notes on #63 (06:08Z, 06:59Z: not on loaded keke; on mei), debs-1 on keke was stopped
  (set aside: scratch debs-attempt1/). The role class moved to mei ~/w/release-snapshot-1211a (synced from scratch wt-snap
  at a1f8db999 with --base origin/next) with the role kit copied (sha equal). debs-2 queued on mei 07:52Z. #64 posted.

## Exact next steps
1. `sh ~/w/.scratch/RELEASE-SNAPSHOT-1211A/status.sh`; wait for debs-2 in the background
   (`sh .../waitsteps.sh debs > .../wait-debs2.txt`; 2 h limit per waiter).
2. After debs passes: move the role class back to keke r1. Stop the driver (pgrep -f "validate.py run --state
   .../st111", then kill PID), `cp hosts-keke-role.toml hosts.toml`, and copy the mei role kit's debs/ outputs to keke
   ~/work/snap-20261211.1-role/debs/. Then start.sh, so that gate/heapnode run on keke r1, which still has smoke's
   products. Plants: see where the driver puts it.
3. h2ph on the new system libc6-dev: `ssh keke 'sh ~/work/RELEASE-SNAPSHOT-1211A/h2ph/h2ph.sh new <deb>'`. Required:
   ALL fails only bits/wchar.ph-class stock-equal files (0 libniji ones), DEB 9/9.
4. Probes + Go TLS on the new system debs: `run-probes.sh <dir with libc6/libc6-dev/libc-bin> new` on keke. Then
   probes/cmp.py, float diff vs stock, float/ulp.py and truth.py on /dev/shm/claude/rs1211a-probes-new/h/out.*.
5. Verdict, NEW triage (A-71 is next free), cdiff, staging check, start-up gains for the notes text (scratch
   gains-stories.txt has each story's own numbers), branch gate on keke r1, report, and hand-back in the brief's format.
