# PRINTF-PLAN-ONCE handoff

Branch `task/printf-plan-once` (from origin/next 99b76e63d; PRINTF-LITERAL-SPAN-4/-5 already on next). Head: the
hand-back commit. Measure-first story (ruling #12041); ruling #12422 ended it after step 1: land step 0 and the split.

## Run 1 jobs (shiki, role sh3, content e50dbb87d; dd8bd6f06 then moved D-12.40 and SR-92 into records/ fragments, which run 2's jobs below cover)

precheck GREEN (printf-plan-once-precheck); `printf-plan-once-gate` direct tier rc 0 (15 min);
`printf-plan-once-counts` (`cargo xtask bench --build-only && cargo xtask bench --compare --counters cbench_opt`,
release) rc 0. Release instr/call libniji / glibc: snprintf_d 491.3 / 582.4, snprintf_x_eq_d 526.3 / 621.5,
snprintf_fmt15 578.3 / 616.4, snprintf_fmt16 573.4 / 616.4, snprintf_fmt27 (then fmt26) 568.8 / 571.2, snprintf_d_d 826.6 / 929.4,
snprintf_lit200 695.6 / 769.7, snprintf_lit4000 2744.3 / 3689.3. No plants: no library code changed. Probe jobs
printf-plan-once-split, -split2..-split5 measured origin/next's tree (step 1); -split5 and -split4's next rows are the
table below, the others failed on the harness (layout trace in a copy, a compile error, a variable clash).

## Run 2 (PRINTF-PLAN-ONCE-2, branch `task/printf-plan-once-2`, mei role s1)

Review CR-PRINTF-PLAN-ONCE-R1 fixed (commit 6b6e40769): the 27-byte row is renamed `snprintf_fmt27` (the string kept,
so run 1's counts stay true; comment and budgets row say 27); D-12.40 and D-4.75 cite §12.6 (formatted output), not
§12.7; D-12.40 states the planning share as a ceiling (a hit still pays the lookup; D-12.23's cache did not pay) and
that the short vector search was measured only standalone with a padded copy (no-copy shape not tried); SR-92 keeps
only same-harness numbers (the +8/+8/+4/+6 deltas against another table are gone). Inherited head dd8bd6f06: clippy
and static green before any change.

Jobs on 6b6e40769 (the hand-back commit adds only this note and the report): `printf-plan-once-2-gate` (mei) rc 0:
`cargo xtask affected --run` (xtask unit tests + static; no library targets), then `cargo xtask bench --compare
--counters cbench_opt` (release, Zen 1). Instr/call libniji / glibc: snprintf_d 491.1 / 576.2 (0.85), x_eq_d 526.1 /
615.3 (0.86), fmt15 578.2 / 610.3 (0.95), fmt16 573.2 / 610.3 (0.94), fmt27 568.6 / 565.1 (1.01), d_d 826.4 / 920.2
(0.90), lit4000 2743.3 / 3586.3 (0.76). No plants: no library code changed.

Premise note (flag #12434): ruling #12422 holds the cache design leg until the full parity measurement; this run
started no cache code. On these counts the no-literal short rows are already 10-16% under glibc in instructions;
only the 27-byte row is at parity (+3.5).

## Done (do not redo)

- Step 0 (#12046): `cbench_opt` rows `snprintf_x_eq_d` ("x=%d"), `snprintf_fmt15` (`abcdefghijkl=%d`),
  `snprintf_fmt16` (`abcdefghijklm=%d`), `snprintf_fmt27` (`request %d served, all good`, 27 bytes), `snprintf_d_d` ("%d %d"),
  beside `snprintf_d`, `snprintf_lit200`, `snprintf_lit4000`; informational `ratio_host` rows in bench/budgets.tsv,
  no limits yet (instr_limits/host_limits rows come with the next limits pass).
- Step 1: the split, recorded in D-12.40 and saturation row SR-92 (fragments under records/; the views regenerate on the train). No library code changed.

## Step 1: release split (shiki, Haswell-EP, NIJI_FULL_PROFILE=1; snprintf(dst, 8, fmt, 42, 42), instr per call)

Variants of `format_planned` built in the role (file restored after): R returns at entry (entry, routing and
format_planned's prologue), P returns after planning. Variant builds are ungrouped (`NIJI_LAYOUT_TRACE=ungrouped`:
a variant's wrong output fails the build's layout trace); next ungrouped = next grouped on every short row.

    format                  next  route(R)  plan(P-R)  render(T-P)  no length route (N)  first call (next)
    "%d"                    410   134       106        170          424 (+14)            413
    "x=%d"                  445   131       116        198          459 (+14)            450
    abcdefghijkl=%d (15B)   545   131       171        243          563 (+18)            550
    abcdefghijklm=%d (16B)  540   131       164        245          519 (-21)            545
    request %d ... (27B)    611   131       197        283          591 (-20)            616
    "%d %d"                 728   131       197        400          747 (+19)            732
    %d + 200 bytes          684*  182       281        232          671 (-24)            691
    %d + 4000 bytes         2606* 443       1933       232          2584 (-24)           2612

* grouped; ungrouped next 695 and 2608 (the variants' base for these two rows).

Byte search, 1..16 bytes (standalone opt-level 3, net of a no-op call): plain loop 2 + 5 per byte (n=1: 2, n=4: 17,
n=15: 72); find_u8 as on next the same + 2, n=16: 14 (vector); a 16-byte mask over a padded copy: ~35 at any length.
So (a) fails (no cheap short vector search; dropping the route costs short rows 14-19), planning is the lever (b),
and the pre-SPAN base rows (SPAN-4 table: 402/437/541/722) put next's residual at +8/+8/+4/+6.

## Ruling in force

#12422 (coordinator, 05:10Z): no design leg now. The cache waits for the full parity measurement against stock
(owner 12-09: residuals wait for one full measurement). If short snprintf formats are still above parity there,
PRINTF-PLAN-ONCE-2 is the design leg: a per-thread cache in the thread descriptor or block, no allocation inside the
call (a signal handler may call snprintf), filled only on a repeated format (a miss must stay near free for programs
cycling many formats); content-keyed as D-12.21, never address-keyed. D-12.23's earlier attempt has no figures.

## Open questions

- render_simple's argument readers generic instead of `&mut dyn FnMut` (#12030's follow-up): not touched ("%d %d"
  renders in 400 of its 728 instructions; a candidate for the same full measurement).
- cbench_opt has two rows named `snprintf_lit200` (the literal-span row and the tail-cost row, 8-byte buffer):
  pre-existing; worth a rename by the bench owner.

## Exact next step

None for this story: land through the train. If the full parity measurement still shows short snprintf formats above glibc, the design leg is as #12422 says (Ruling in force). The run 1 harness (split2.sh/split5.sh, findbench.rs) is in the story's work directory on shiki and on the coordinator host's ~/work/PRINTF-PLAN-ONCE.
