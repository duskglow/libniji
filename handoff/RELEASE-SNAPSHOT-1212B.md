# RELEASE-SNAPSHOT-1212B: snapshot 2026-12-12.2 of a9379f1d3 (shift 2 handoff)

Branch `task/release-snapshot-1212b`. Snapshot head `a9379f1d352aa07b4d6aa54f5d6a0d62c7c6dfc0` (origin/next at start),
serial **2026-12-12.2**, previous 2026-12-11.1 (`~/w/.scratch/RELEASE-SNAPSHOT-1211A/st111`). State
`~/w/.scratch/RELEASE-SNAPSHOT-1212B/st122`; scripts in that scratch dir (start.sh, status.sh, waitsteps.sh,
waitall.sh <fails seen>, aside_step.py, layout6.py, gains.py, startre.py, harness/). Role memory:
~/w/.team/release-engineer/STATE.md (current).

## Done (do not redo)
- Shift 1: kits (mismatches 0, lint 0, NO hc overlay), driver, debs PASS (identical=9, SRC 18/18, NMU 7+2,
  REPREPRO ok, rustc-web 1.96 9/9), step 00 six builds identical on 55 layout lines (#71/#72 fixed), release notes:
  nothing pending. Sources: .dsc 1dac1e0f87d8cd51.., orig 0d1d7d60df3ccba2.., debian 53cf639989c9746b.. (full sums:
  st122/evidence/debs/log lines 1-3).
- Step 1 (keke, Zen 1, 12-12.2 .dsc system debs): probes p1-p6, iconv, float, hyper, text, gotls = 12-11.1 baseline
  except deb names (+ cgoc-static TLS offset: smaller static binary). Text smoke = trixie on all lines (dyn+static).
  Hyper: libniji <= 0.407 ulp of exact, stock up to 1.58. Go TLS 8/8 rc 0. Evidence scratch probe-results/keke/new/.
- Step 1b aom (#32): 22 rows, differ-from-trixie 0 (12-11.1: 2).
- Step 0: h2ph 2233 headers -> 2234 .ph, 0 fail perl -c; DEB 9/9 PASS (keke h2ph/new/out/summary.txt); hc step pass.
- Kit fix: heapnode.sh (role kit) and gaimass.sh (zen1 kit) named test targets moved by 097f9a7b9 (now
  `-p niji-products --test image|system -- <module>::`); attempt 2 of both passed (heapnode 11 passed; gaimass rc 0).
- Commit 9fbfd0588: steps.toml plants `caught` extract reads the total (`(\d+) CAUGHT,`); new summary's
  "0 CAUGHT (timeout)" made 6/6 judge caught=0 (blocking FAIL). Test PlantsCountsTheTotalCaught (fails without fix).
- Verdict (17:20Z, scratch verdict-mid4.txt): 110 pass, only advisory hdrdiff FAIL; plants (6/6 caught), gate pass.
  NEW lines all classified: scratch triage.txt holds A-75..A-80 (texts, regexes, reasons). Standing rc-1 steps listed there.

## Running at hand-over
- Driver: cdiff (mei, started ~16:01Z, ~2.5 h), g14b, g14bstock. `sh status.sh`.

## Next step
1. Add A-75..A-80 from triage.txt to tools/snapshot/allowed.toml, one commit each (re-run startre.py on the final
   verdict for A-79/A-80 regexes). Push.
2. When the driver ends: `validate.py verdict` (prev st111); classify g14b/g14bstock (rc 1 standing) and cdiff NEW
   rows (KNOWLEDGE: reference-only moves); cdiff with rerun-on-signal per tools/snapshot/README.md.
3. Staging: keke ~/release-staging/snapshot-20261212.2 (stage step did it: diff its SHA256SUMS against the role kit's debs).
4. Branch gate + plants (plant: revert the `CAUGHT,` comma; the new test must catch it) on keke n3 (role steps are
   done), then precheck with those labels; hand back `COMPLETE: snapshot-ready at a9379f1d3` with gains (scratch gains.txt).
