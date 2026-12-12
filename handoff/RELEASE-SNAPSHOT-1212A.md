# RELEASE-SNAPSHOT-1212A: snapshot 2026-12-12.1 of b5279f59f (shift 1 handoff)

Branch `task/release-snapshot-1212a` (release notes 8a4bfd29e). Snapshot head `b5279f59fe721dcbc5d50ae09d9c8217b91aa88c`
(origin/next at start), serial **2026-12-12.1**, previous 2026-12-11.1 (`~/w/.scratch/RELEASE-SNAPSHOT-1211A/st111`).
State `~/w/.scratch/RELEASE-SNAPSHOT-1212A/st121`; scripts in that scratch dir (start.sh, status.sh, waitsteps.sh,
aside_step.py, kit.sh, lint.sh, hosts.toml). Role memory: ~/w/.team/release-engineer/STATE.md (same content, kept current).

## Done (do not redo)
- Kits, mismatches 0 and lint 0 (forbid a1f8db999 0f20730ba), NO hc overlay: mei ~/work/snap-20261212.1 (skylake-sp),
  keke ~/work/snap-20261212.1 (zen1), shiki ~/work/snap-20261212.1-role (role kit moved keke -> scratch -> shiki).
  hosts.toml: role class = shiki ~/w/sh5 (synced at b5279f59f with base origin/next; keep it there).
- Driver started ~01:52Z (run-1.log). smoke rc 0 (1424 s), source rc 0 (427 s).
- Release notes 8a4bfd29e: published 12-11.1 notes inserted; dropped DYN-START-INSTR-PROFILE, HEADERS-H2PH-CONSTANTS,
  HEADERS-H2PH-TRANSLATABLE, HEAP-RELEASE-EMPTY, LD-ELF-VIEW-ONCE-2; ~/work/release-notes-pending emptied (file in
  scratch notes-pending-moved/). Landed stories' measured gains for the notes text: scratch gains.txt (gains.py).
- Probe harness moved to shiki ~/work/RELEASE-SNAPSHOT-1212A (run-probes.sh DEBDIR TAG; new text smoke
  float/p9_text_cursor.c, run through float.sh: niji dyn, niji static, stock trixie, host). Baseline base111 (12-11.1
  debs): probes/iconv/float/gotls equal to 1211A's keke results; hyper differs only in stock's own atanhl(0.5L) (CPU
  class); text smoke niji dyn+static = trixie on all 76 lines. h2ph harness (h2ph/h2ph.sh NAME DEB) base111: 0 of 2234
  fail, DEB 9/9 (= 1211A). Go in /dev/shm/claude/rs1212a-go (re-extract with gotls/getgo.sh if gone).

## Open: debs-1 FAILED (rc 1, 2325 s, shiki): coexist .dsc debs differ from build.sh coexist
- Evidence: st121/evidence/debs/log lines 50-90: `ROOT: identical=7`; the 7 system debs are byte-identical, but
  `ROOT: DIFFER coexist/niji6-dev_...` and `coexist/niji6_...` (dsc a85b6abc../ba098531.. vs ref 3b5540b9../b3ad07ff..).
  Because of this no coexist debs were copied, so `MVEC: FAIL no libmvec in niji6_*.deb` and `DEBS bad=1` follow from it.
  SRC 18/18 ok, binNMU ok (+0yohane1 on 7, 2 plain), system checks ok. 12-11.1 had identical=9. The brief says any
  difference is BLOCKED.
- Not yet known: what differs. The two differing debs were not kept (the root is discarded; only nmu/coexist debs
  remain in the role kit). Suspects, unverified: something new since a1f8db999 that makes the coexist products
  non-reproducible between two builds in one root, e.g. LAYOUT-DYN-TRACE-4 (libc.so.6 laid out from dynamic traces)
  or TRACE-GUARD-CPU-2 / HOT-TRACER-INT3-2 (trace_gdb.py), if a trace result depends on load or timing.
- Next step: read the team channel; compare the two builds' coexist debs (rerun the ROOT comparison keeping both, or
  build the coexist products twice and diffoscope/cmp the extracted files: which file, which section). If the cause
  is a libniji build non-determinism, post a `finding` and `request` a fix story from the coordinator (charter: not
  ours to fix), then hand back BLOCKED. A debs rerun (aside_step.py debs <marker>, then start.sh) only if the cause is
  shown to be a one-off; do not loop.
- Steps 0/1 on the new debs, the verdict, cdiff, staging and the branch gate all wait on debs.
