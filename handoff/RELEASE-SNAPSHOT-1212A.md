# RELEASE-SNAPSHOT-1212A: snapshot 2026-12-12.1 of b5279f59f: BLOCKED at debs (shift 2 handoff)

Branch `task/release-snapshot-1212a` (release notes 8a4bfd29e). Snapshot head `b5279f59fe721dcbc5d50ae09d9c8217b91aa88c`
(origin/next at start), serial **2026-12-12.1**, previous 2026-12-11.1 (`~/w/.scratch/RELEASE-SNAPSHOT-1211A/st111`).
State `~/w/.scratch/RELEASE-SNAPSHOT-1212A/st121`; scripts in that scratch dir. Role memory: ~/w/.team/release-engineer/
STATE.md (kept current) and KNOWLEDGE.md (1212A lessons added).

## Done (do not redo)
- Kits, mismatches 0 and lint 0, NO hc overlay (mei/keke ~/work/snap-20261212.1, shiki ~/work/snap-20261212.1-role).
- Driver: smoke rc 0 (1424 s), source rc 0 (427 s), debs-1 rc 1 (2325 s, shiki). Driver stopped; the other 111 steps wait on debs.
- Release notes 8a4bfd29e (12-11.1 published notes in, covered fragments dropped, pending dir emptied).
- debs-1 diagnosed (shift 2): two libniji build defects, both new since 12-11.1 (a1f8db999):
  - team #71: the build is not reproducible. Of the six product builds in the clean root, five agree on every layout line.
    build.sh coexist alone laid out libc.a window bin 1 at 61212 B (the others 61276) and libc.so.6 with 521 hot-text
    sections (the others 520). That is why the coexist debs differ (the system pair is byte-identical). The planner
    (xtask/src/bins.rs) is deterministic for its inputs, so a trace result varies between builds. Suspect (unverified):
    the fork/forkmt traces. Logs: scratch debs1-diff/ (copies of shiki role kit debs/root/*.log).
  - team #72: the rustc-web 1.96 proof build fails the LAYOUT-DYN-TRACE check ("exact_small_into at 0x74380 is before
    __umodti3 at 0xcb230, which the plan puts first"). 12-11.1 passed with the same rustc-web, and LAYOUT-DYN-TRACE-4
    landed after it.
  - Request #73 to the coordinator: two fix stories; recommended a BLOCKED hand-back with no debs attempt 2.
- Step 1 on the .dsc system debs (byte-identical to build.sh system): p1-p6 27/27 rc 0 (dyn, static, stock), ISO-2022-JP
  and UTF-7 round trips (bytes equal stock), float-parse = trixie, text smoke (wcschr wcsspn wcscmp wcstol wcstod strtok_r
  strsep strptime; short + 4000-char tail) niji dyn+static = trixie on all 76 lines, x87 hyper niji <= 0.420 ulp of the
  exact value (stock 1.58), Go TLS 8/8 rc 0. Every output equals the 12-11.1 baseline except the deb names.
  Evidence: scratch probe-results/new/.
- Step 0 h2ph: libc6-dev sha 644839237e.., 2234 .ph, 0 fail perl -c; Debian perl header check 9/9 PASS.

- Step 0 hc (iquote coexistence + h2ph values, from the tree, NO overlay), run by hand on shiki
  ~/work/RELEASE-SNAPSHOT-1212A/hcman (run.sh: the zen1 kit's hc.sh; system libc6-dev + NMU coexist niji6-dev, headers only):
  system, coexist and tree rc 0, 27572 units ok each, problems-FAIL 0, 0 unit lines differ from the tree. The two Yohane
  header fixes (H2PH-SIZEOF-LIMIT, HC-COEXIST-IQUOTE) hold without the overlay. Log: scratch probe-results/new/hc-manual-run.log.

## Open
- The coordinator's answer to #73 (no answer at hand-back, 03:20Z).

## Next step
The run is handed back BLOCKED: debs (#71 non-reproducible layout, #72 rustc-web 1.96 build). After the fix stories land,
a new snapshot of the new next. Do NOT start a debs attempt 2 at b5279f59f without a ruling (it hides #71 and cannot fix #72).
The release notes commit 8a4bfd29e can carry over to the next snapshot branch (its fragments are still pending).
