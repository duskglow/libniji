# CI-GATE-TREND-CAUSE handoff (planning; done)

Branch task/ci-gate-trend-cause. Deliverable: docs/plans/CI-GATE-TREND-CAUSE.md; briefs in
handoff/CI-GATE-TREND-CAUSE/ (CI-INSTR-NO-ROUNDS, CI-INSTR-NIJI-ONLY-COUNTS, PRODUCT-CACHE-KEY-INPUTS,
CI-INSTR-COUNT-ONE-PASS), ranked in the report section 5.

Sources: keke ~/logs/jobs.tsv and ~/logs/ci-instr-*.log (1,029 logs); mei ~/logs/jobs.tsv (ci-gate rows).
Scripts and extracted data: ~/w/.scratch/CI-GATE-TREND-CAUSE/ (instr_marks.sh run on keke, instr_trend.py,
instr_join.py, instr_seq.py, instr_load.py, critical.py, hot_rows.py, measure.sh, measure3.sh).
Measurements on mei role s4 at c356487b9: ci-gate-trend-cause-measure (rc 1: --count-runs 1 is refused by xtask, min
2; its build and memref round are valid), -measure2 (rc 0), -measure3 (rc 0; it added and removed an untracked
docs/zz-* marker in the role copy only).

Not done (open): the 11-07 rounds +92 s mechanism; picking between c9378a18c and 28a881e70 for the 11-17 step; the
11-24 fall; the ci-gate serial-tail independence and the 48 long tests (coordinator note: ci-gate section short).
Do not redo: the trend tables (scripts above regenerate them in seconds).
