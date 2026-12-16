# LAYOUT-JITTER-PLAN handoff

Branch task/layout-jitter-plan (from next 73f10066a). Deliverable: docs/plans/LAYOUT-JITTER.md; proposed code briefs in
handoff/LAYOUT-JITTER-PLAN/ (LAYOUT-TRACE-MEASURED, LAYOUT-JITTER-JUDGE). No product code.

Measured (mei, role s2, fast): jobs layout-jitter-plan-ljp-measure, layout-jitter-plan-ljp-measure2; scripts and outputs in
mei ~/work/LAYOUT-JITTER-PLAN/s (run.sh, run2.sh, measure.sh, fmap.py, getenv.py, sgetenv.py, out/{A,B}).

Findings: next + HEAP-PARK-RELEASE-3 heap change = next on every start-up row (DYN_TRUE 46, TRUE 10, hot_text_products
rc 0); dynamic true runs 3 exit-path functions outside every bin; getenv signature change is real outlining (gdb).

Not done: the cold-pad sweep (global_asm pad in niji-boundary refused by its unsafe_code lint; build rc 1).
Open for the owner: the #4347 amendment (plan section 4); unholding HEAP-PARK-RELEASE-3.
Next step: coordinator submits LAYOUT-TRACE-MEASURED; HEAP-PARK-RELEASE-3 merges next and reruns its gate.
