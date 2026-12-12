# RELEASE-SNAPSHOT-1212C: snapshot 2026-12-12.3 of e7228f225 (libniji#33, mesa MAP_ANON) — shift 1 handoff

Branch `task/release-snapshot-1212c`. Snapshot head `e7228f2254acb18f54266b92a952661959e294d4` (origin/next at start,
commit date 12-12 17:32Z, holds 458f0910e HEADERS-MAP-ANON), serial **2026-12-12.3**, previous 2026-12-12.2
(`~/w/.scratch/RELEASE-SNAPSHOT-1212B/st122`). State `~/w/.scratch/RELEASE-SNAPSHOT-1212C/st123`; scripts in that
scratch dir (start.sh, status.sh, waitsteps.sh, aside_step.py, kit.sh, lint.sh, layout6.py, gains.py, step1.sh, m33/).
Role memory: ~/w/.team/release-engineer/STATE.md (checklist, current).

## Done (shift 1, 18:32-18:50Z)
- Kits from 12-12.2's: mei ~/work/snap-20261212.3 (skylake-sp), keke ~/work/snap-20261212.3 (zen1) and
  ~/work/snap-20261212.3-role; mismatches 0, lint 0 (forbid a9379f1d3, b5279f59f), no hc-overlay; no test target
  removed or renamed since a9379f1d3. Role tree keke ~/w/n3 synced at e7228f225 with --base origin/next (keep it).
- Driver started 18:35Z (`validate.py run ... --wait`, run-1.log). Check with `sh <scratch>/status.sh`.
- 1212B's branch is not on next: its plants-extract tool fix cherry-picked (7e65bd43e, 496390471 = 9fbfd0588,
  3b68a1afe); A-75..A-80 (12-12.2-scoped) not carried. Team post #107 tells the coordinator (landing order).
- Release notes 5a7787302: published 12-12.2 notes inserted; 15 described fragments dropped; kept
  BENCH-COMPARE-LIBC (not described), DLOPEN-NOLOAD-ERROR and HEADERS-MAP-ANON (this snapshot's).
- Harness on keke ~/work/RELEASE-SNAPSHOT-1212C/h (1212B's, paths repointed; Go in /dev/shm/claude/rs1212c-go).
- Step 1c built and baselined:
  - (a) h/m33/m33.sh + m33cmp.py: the fix's matrix (s07.d/50-map-anon-order.py rows + mesa's #ifndef row) x
    linux/mman.h after x gnu17/c11 x {-w, -Wall -Wextra, +-Wsystem-headers} x {niji, host 2.39, trixie 2.41}, plus
    the mmap call. On 12-12.2: 72 blocking DIFF (catches #33). INFO cells (kernel header + -Wsystem-headers) are
    not blocking: the fix's test does not count warnings there, the two stock libcs differ there themselves (12 vs 25
    warnings), and HEADERS-MAP-ANON's handoff names libniji's extra kernel-spelled redefinitions there.
  - (b) h/m33/mesa.sh: clean trixie root (mmdebstrap), Debian's mesa 25.0.7 orig (sha256 592272df..; rtasm_execmem.c
    sha256 e5a77a4a..), mesa's own meson setup (dpkg-buildflags, buildtype plain, b_ndebug, softpipe only), ninja
    builds only rtasm_execmem.c's object. Stock: rc 0, 0 warnings, mmap64, $0x22. 12-12.2: rc 1, 'MAP_ANONYMOUS
    undeclared' at :43:23 (= #33).

## Next step
1. Wait for smoke, source, debs (`sh <scratch>/waitsteps.sh smoke source debs` in the background; 12-12.2 debs took
   6570 s on keke).
2. After debs: step 00 six-build layout (layout6.py on the role kit's debs/root/{dpkg-buildpackage.log,
   -nmu.log, ref-system.log, ref-coexist.log} and debs/web log; libsha.sh), rustc-web (debs/web), SRC/REPREPRO lines.
3. `ssh keke 'setsid nohup sh ~/work/RELEASE-SNAPSHOT-1212C/h/step1.sh > /dev/null 2>&1 < /dev/null &'` (steps 1, 1b,
   1c, 0 h2ph on the new system debs; writes h/step1.done). Compare with 1212B's results (keke
   ~/work/RELEASE-SNAPSHOT-1212B/*-new.txt) and stock; m33cmp-new.txt must show 0 blocking differences; mesa-new.txt
   RESULT rc=0 with 0 warnings like stock.
4. Verdict triage (only FAIL and NEW lines), A-81 onwards one commit each; cdiff; staging check; branch gate + plants
   on keke n3 after the role steps end (the branch changes tools/snapshot).
