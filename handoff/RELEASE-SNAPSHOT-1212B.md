# RELEASE-SNAPSHOT-1212B: snapshot 2026-12-12.2 of a9379f1d3 (final, shift 3)

Branch `task/release-snapshot-1212b`. Snapshot head `a9379f1d352aa07b4d6aa54f5d6a0d62c7c6dfc0` (origin/next at start),
serial **2026-12-12.2**, previous 2026-12-11.1 (`~/w/.scratch/RELEASE-SNAPSHOT-1211A/st111`). State
`~/w/.scratch/RELEASE-SNAPSHOT-1212B/st122`; final verdict `verdict-final.txt` in that scratch dir. Role memory:
~/w/.team/release-engineer/ (STATE.md, KNOWLEDGE.md current).

## Result: SNAPSHOT-READY a9379f1d352aa07b4d6aa54f5d6a0d62c7c6dfc0
- 113 pass, 1 fail (advisory hdrdiff rc 1, recorded A-75), 0 not run; 0 new differences, 59 recorded.
- Recorded this run: A-75 hdrdiff rc (attribute spellings only), A-76 fm (4 lfs configurations), A-77 y13 (ld.so debug
  size), A-78 plants summary format, A-79/A-80 start-up gains (Zen 1 / Skylake-SP, about -0.2% user instructions).
- Tool fix: 9fbfd0588 (plants step's caught extract reads the total; test PlantsCountsTheTotalCaught), comment 3b68a1afe.
- debs: identical=9, SRC 18/18, binNMU 7 suffixed + 2 plain, REPREPRO rc 0 (dsc into unstable, nmu into excalibur),
  rustc-web 1.96 build rc 0 with 9/9 debs passing the product check. Six product builds identical on 55 layout lines.
- Steps 0, 1, 1b pass (shift 2; see STATE.md). Staging keke ~/release-staging/snapshot-20261212.2: 12/12 equal to the
  role kit, sha256sum -c rc 0.
- cdiff rc 0, 8052 s: TOTAL differing 96 (12-11.1: 98), noisy 7 (4), RESULT rerun=2 rerun-kept=25 rerun-dropped=2
  (12-11.1: 1/25/0), rerun subset differing 7 (4). The verdict records all of these; no NEW row.
- Branch gate release-snapshot-1212b-gate-b1 (keke n3 at 3b68a1afe) rc 0; plants release-snapshot-1212b-plants-b1 1/1
  caught (handoff/RELEASE-SNAPSHOT-1212B-plants.txt). Later commits are handoff/ only.

## Open
- None blocking. The coordinator publishes the tag and tells Yohane.

## Next step
- None for this run. Next snapshot: next free A-id A-81; lint forbid heads a9379f1d3 and b5279f59f.
