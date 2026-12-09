# STDIO-ENGINE-DESIGN-ANALYSIS: handoff

Branch `task/stdio-engine-design-analysis`, base `next` b2af8d87f. Research only: no product code changed.

**Deliverable.** `docs/plans/STDIO-ENGINE-DESIGN-ANALYSIS.md` contains the map, the measured gaps and the
design answer. The probe sources, runner, profile script and `summary.txt` are in
`docs/plans/STDIO-ENGINE-DESIGN-ANALYSIS/`.

**Answer.** The gaps are not local. They follow libniji's tier boundary:

- printf's simple tier vs the general engine: about +1,000 instructions per call for the same output.
- The paths with no fast tier trail by 1.2-5.6x: wide printf, scanf, strtof, and strtod's general path.
- The number-to-text core and the output window are sound and ahead of the reference.

The plan proposes three designs: (A) one directive interpreter, (B) one windowed input model, and (C) one
fast float-parse core from the cited papers. Section 5 lists the decisions they need.

**Jobs (shiki, role sh1):**

- `stdio-engine-design-analysis-so`: products at b2af8d87f.
- `stdio-engine-design-analysis-counts`: 55 rows × 3 runs per side. Raw files are in
  `~/work/STDIO-ENGINE-DESIGN-ANALYSIS/{niji,host}.{1,2,3}.err`.
- `stdio-engine-design-analysis-profile`: libniji-only `perf report` of the general printf path, fscanf,
  swprintf and sscanf.
- `stdio-engine-design-analysis-precheck`: the hand-back precheck.

**Decisions in force.**

- The coordinator note applies: no libc or libm source of any project. Only specs, the papers cited,
  black-box counts of the reference and libniji's own code were used.
- On the static libniji build, column 7 of the `ctr` line (user-only instructions) reads 0, so the figures
  use column 3 for both sides. On the host build the two columns agree within 0.2%.

**Open questions.**

- The owner's decisions 1-5 in plan section 5.
- strfmon's 1.4-1.6x was not profiled.
- libniji's allocation count per call was not measured: the shim works only on the dynamic reference build.

**Do not redo.** The family map and the tier-pair counts. To reproduce, run `run_counts.sh <role tree>
<work dir>` in a directory holding the probe files.

**Exact next step.** The owner rules on section 5. If decision 1 is (a), brief a prototype story for
design A, gated on the `bench/instr_limits.tsv` printf rows plus the tier-pair rows of section 2.1, which
are worth adding as bench rows.
