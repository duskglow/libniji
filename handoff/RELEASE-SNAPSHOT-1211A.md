# RELEASE-SNAPSHOT-1211A: snapshot 2026-12-11.1 of a1f8db999 - SNAPSHOT-READY

Branch `task/release-snapshot-1211a` (allowed.toml A-71..A-74; release notes 8e637865a + 2bd70769b; merge of origin/next
1f1fbffc9 per ruling on team #67). Snapshot head `a1f8db99918a22a88463f6a7aecaeb42b14ac9c5`, serial **2026-12-11.1**,
previous 2026-12-10.2 (`~/w/.scratch/RELEASE-SNAPSHOT-1210B/st102`). State `~/w/.scratch/RELEASE-SNAPSHOT-1211A/st111`.

## Result
- Verdict (scratch verdict-final3.txt): `SNAPSHOT-READY a1f8db99918a22a88463f6a7aecaeb42b14ac9c5`; 114 pass, 0 fail,
  0 new, 93 recorded. report.txt: no FAIL, no NEW line.
- debs (mei, 3246 s): ROOT identical=9 (9/9 .dsc debs byte-identical to build.sh); SRC 18/18 ok (Source: niji, Version
  2.39+niji20261211.1-1 / 0.0~snapshot20261211.1+a1f8db99918a; binNMU +0yohane1 on 7 arch debs, 2 arch:all plain);
  REPREPRO dsc and nmu include rc 0, 9 entries each; rustc-web 9/9 pass the product check, WINDOW-BIN-BYTES ok.
- Staging keke ~/release-staging/snapshot-20261211.1: SHA256SUMS = role kit debs 12/12. Sources: orig.tar.xz 442b42c7b2c9b7e0..,
  .dsc cc8cb56479d28fd3.., debian.tar.xz 49bb42f2b7d9fe14.. (full sums in that SHA256SUMS).
- h2ph (#31): 0 fail of 2234 .ph (12-10.2: 4), Debian perl header check 9/9 incl sys/socket.ph (#66).
- Probes: p1-p6 9/9 ok dyn+static (static = the deb's libc.a), ISO-2022-JP/UTF-7 ok, float-parse = stock, x87 hyperbolic:
  7 lines differ from stock (tanhl 0.5L 2 ulp, six 1 ulp), libniji <= 0.42 ulp of the exact value, stock up to 1.58
  (flag #9718 pattern); errno/special equal. Go TLS #30 8/8 rc 0.
- Start-up (A-73/A-74; same run, same kit): pie0 -14.3%, pie3 -19.5%, time -14.6%, res0 -15.6% (Zen 1) / -15.5%
  (Skylake-SP); user faults -4 or -5; one system call fewer. A-72: the loader-proof kit change moved startup215 only.
- hc: kit overlay (rulings on team #68 and #70) at keke ~/work/snap-20261211.1/hc-overlay/a1f8db999.../spec/tools/
  header_checks/: h2ph.py sha256 14150f87b2b73875ab2df60928315a59c9429daab0eadde24fe9b7eeb4e36806 (diff scratch
  hcfix/h2ph-sizeof.diff, 600eeac7f4822e52..: sizeof expansions count as an h2ph limit) and iquote.py sha256
  09b2ecebc94d030f60aac119926cbc34c9e7bfa48a1509b416fa036db4190d5b (diff hcfix/iquote-coexist.diff, 1e63859d1d8cace4..:
  an include dir that ships kernel UAPI headers runs case A only, with a NOTE). Both are gaps in checks for the coexist tree,
  which ships kernel headers; no header defect. hc-3 rc 0 (system/coexist/tree 0 failed). Repo fix: H2PH-SIZEOF-LIMIT.
- Branch gate `release-snapshot-1211a-gate` on keke r1 rc 0; precheck GREEN at 3dddb5e74 (later commits: handoff/ only).
- #69: no snapshot job left on mei; coordinator restores the hold in the 22:00Z window.

## Not to redo
Everything above. A lesson for next time (KNOWLEDGE.md): hc's log lists only ~19 FAIL lines (check problems-FAIL=N).
I missed 6 iquote FAILs in attempt 1 for that reason, which cost a second ruling round.

## Next step
None: the coordinator publishes the tag. The next snapshot's next free A-id is A-75.
