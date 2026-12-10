# HOT-TEXT-PRODUCTS-COST: where hot_text_products' gate time goes, and what to cut

Branch task/hot-text-products-cost (planning; no code changed). Base origin/next f05720426. Data and scripts:
`~/w/.scratch/HOT-TEXT-PRODUCTS-COST/` (per_test_all.tsv, table.tsv, wrap.tsv, run1.txt, selgates.tsv).
Measurement job: keke `hot-text-products-cost-counts` (kind counts, rc 0; log keke:~/logs/hot-text-products-cost-counts.log).

## Verdict in one paragraph

85% of the long test is four gdb traces, not the pad matrix. `init_data_clusters_hold_at_every_text_phase` took
88.5 s alone on keke (1.00 CPUs utilised, 131.6 G user + 9.1 G kernel instructions). 75.6 s of that is its traced
tail: one link, `canon_host.sh` and 4 runs of `tools/hottext/trace_gdb.py`, at 18.5-22.1 s and 26.0-27.4 G user
instructions each. The 14 padded links and 18 fault probes, the "phases", take 12.8 s. The same probe run under gdb
without the tracer costs 0.29 s and 0.45 G, so 98% of a trace is the tracer's own work over the probe's 9,100
functions (177 run). So "build once and share across phases" (candidate 1) has about 13 s to work on and fails.
Splitting the test (candidate 2) cuts no test-seconds. It does shorten the step wall wherever this test is the step's
tail, and in small story gates it is: a 1-target mei gate's `test -p niji` step is 116 s, against 107-147 s for this
test alone. Candidate 2 is briefed; it passes the wall form of the rule only (see the rule). Candidate 3 fails the
rule and needs a ruling I do not recommend. The root cause is the tracer's per-function cost. That is a
measure-first planning brief, because the mechanism is not yet identified.

## Decision rule (stated after the per-test table, before the breakdown counts were read)

A change is worth a story only if no bound, pad, phase or mode is checked less, AND it saves at least 2 step-min per
gate that selects the target, in one of two forms:
* (a) CPU share, the trend's own model (GATE-TREND-1210): saving = test-s saved (main + native) × the fitted host
  factor (mei 0.263, shiki 0.367, keke 0.553; gate-weighted pooled 0.399). 2 step-min = 120 step-s ≈ 300 test-s.
* (b) critical path: the reduction of the `test -p niji` step wall in gates where this target is the step's tail.

Check of (a) against the premise: the whole target is 325 + 255 = 580 CI test-s (medians below) × 0.399 = 3.9
step-min per gate. The premise gives 74.9 step-min/day over 59/3 gates/day = 3.8. They agree. **Consequence: by (a)
the long test is worth only 241 test-s × 0.399 = 1.6 step-min per gate.** No change confined to it can reach 2
step-min by (a), not even deleting it. The trend model is a CPU-share model, so it cannot see tail effects; the gate
wall the trend alert measures can. Form (b) is there for that reason.

## Per test (step 1): 10 CI gates on mei, 2026-12-10 (ci-gate-6ec8deb9e… is the 11th, excluded)

Seconds per pass, median (min..max), from nextest's per-test lines in `~/logs/ci-gate-*.affected.log` (pass 1 = the
7,729-test main pass, pass 2 = the 4,887-test native pass, runner `xtask pass2-exec`). Sum per run: main median 325 s
(269..933), native 255 s (235..266). The brief's 399/241 are medians over 68 runs; these are the last 10.

What the long ones build and run (from the source; counts from the keke job, wrapped run of the long test):
* `init_data_clusters_hold_at_every_text_phase`: 14 padded links of `page_faults.c` against libc.a (pre ×4, cold ×4,
  lbss ×2, data ×4). Each link recompiles page_faults.c (`cc -O1 -static`; with the pad `.s` assembled and `ld -r`'d:
  29 cc, 14 ld calls in all, 8.1 s, 11.8 G). `.rodata1`/`.data1` spans are read with readelf (28 calls, 0.7 s).
  18 fault probes (lbss and data pads × true/tool/fork, 6 runs each, about 5 s). Then one unpadded link, `canon_host.sh`
  (2.6 s, 6.0 G) and **4 gdb traces** (true, locale, tool, fork): 81.3 s and 106.7 G user instructions of the wrapped
  run's 99.8 s. The fault-count equality is compared ACROSS the lbss/data pads, so those 6 pads must stay in one test.
* `init_zero_fault_calls_hold_at_every_text_phase`: 8 links (pre/cold × 4 pads, the same links as above) and 24 fault
  probes (mktime, strings, rebind).
* `init_startup_rodata_stays_in_one_window_for_any_text_size`: 16 links, section spans only.
* `init_prefixed_interpreter_trace_…`: median 11 s but **519-540 s in 4 of the last 13 CI main passes** (bimodal: a
  wait, not work; INFORMATIONAL below).

| test | main s | native s |
|---|---|---|
| init_data_clusters_hold_at_every_text_phase | 147.1 (107.2..208.5) | 94.1 (82.4..97.1) |
| init_zero_fault_calls_hold_at_every_text_phase | 21.1 (18.6..26.3) | 19.6 (17.3..20.6) |
| init_startup_rodata_stays_in_one_window_for_any_text_size | 17.9 (14.4..20.8) | 15.0 (13.7..17.2) |
| init_prefixed_interpreter_trace_reads_no_host_file_and_matches_the_products_trace | 11.1 (9.0..540.3) | 10.3 (7.9..12.7) |
| init_fork_child_stays_within_its_page_fault_bound | 10.0 (6.0..12.2) | 7.8 (5.9..8.7) |
| init_startup_data_pages_hold_at_every_data_phase | 9.0 (7.4..10.0) | 8.3 (7.3..9.0) |
| init_first_localtime_r_stays_within_its_page_fault_bound | 8.9 (6.4..11.9) | 7.6 (5.3..8.9) |
| init_short_programs_stay_within_their_page_fault_bounds | 8.7 (6.8..10.0) | 7.9 (6.1..10.1) |
| init_coreutils_shaped_program_stays_within_its_page_fault_bound | 8.6 (6.7..14.0) | 8.0 (7.1..9.3) |
| init_first_float_conversion_stays_within_its_page_fault_bound | 7.9 (6.1..11.8) | 6.7 (5.1..8.9) |
| init_first_localtime_r_and_mktime_stay_within_their_combined_page_fault_bound | 7.8 (6.2..13.5) | 7.0 (6.0..9.6) |
| init_dynamic_startup_only_program_stays_within_its_page_fault_bound | 7.6 (6.7..15.0) | 7.4 (6.6..8.5) |
| init_first_string_calls_after_printf_take_no_text_fault | 7.4 (5.8..11.7) | 6.4 (4.2..7.8) |
| init_dynamic_startup_fault_count_does_not_depend_on_the_file_system | 7.2 (6.2..13.9) | 7.5 (5.3..8.9) |
| init_second_bindtextdomain_gettext_takes_no_text_fault | 6.3 (5.2..8.6) | 7.0 (4.0..8.8) |
| init_first_mktime_after_localtime_r_takes_no_fault | 6.3 (5.4..8.4) | 7.4 (5.3..9.9) |
| init_static_probe_has_no_got_at_any_relro_size | 5.0 (3.5..6.5) | 4.6 (3.7..5.0) |
| init_static_pie_keeps_one_writable_segment_at_every_data_phase | 4.9 (3.5..5.6) | 3.6 (3.3..4.2) |
| harness_staged_copy_execs_while_other_threads_spawn | 4.9 (4.7..6.0) | 4.2 (4.0..4.5) |
| init_startup_data_accesses_are_in_the_data1_cluster | 4.4 (3.8..5.2) | 4.1 (3.5..4.7) |
| init_window_bins_start_on_window_boundaries | 1.4 (0.9..1.8) | 1.2 (0.9..2.0) |
| init_startup_names_sit_in_one_window | 1.4 (1.0..1.7) | 1.2 (0.8..1.5) |
| harness_relay_names_a_failed_exec_and_its_errno | 1.4 (0.9..1.9) | 1.0 (0.6..1.5) |
| init_startup_path_lies_in_the_hot_text_range | 1.4 (1.1..2.1) | 1.2 (0.8..1.5) |
| init_no_library_text_precedes_the_hot_group | 1.4 (1.0..1.9) | 1.2 (1.1..1.8) |
| init_startup_state_follows_the_declared_order | 1.3 (1.1..1.9) | 1.2 (0.9..1.9) |
| init_startup_group_ends_inside_the_first_fault_around_window | 1.2 (0.8..1.7) | 1.0 (0.7..1.8) |
| init_dynamic_start_system_calls_stay_within_their_bounds | 1.1 (0.9..1.3) | 0.9 (0.8..1.1) |
| init_dynamic_empty_main_stays_within_its_instruction_bound | 1.0 (0.8..1.1) | 0.9 (0.8..1.0) |
| init_startup_state_statics_are_in_data1 | 0.6 (0.6..0.9) | 0.5 (0.5..0.8) |
| init_dynamic_empty_main_makes_no_removable_start_system_call | 0.5 (0.3..0.6) | 0.5 (0.4..0.5) |
| init_explicit_run_maps_the_program_without_a_whole_file_view | 0.5 (0.4..0.6) | 0.4 (0.3..0.5) |
| init_written_startup_objects_are_in_the_data1_cluster | 0.4 (0.3..0.5) | 0.4 (0.3..0.7) |
| init_cold_startup_functions_are_grouped | 0.4 (0.2..0.4) | 0.3 (0.2..0.3) |
| harness_failed_run_reports_its_stderr | 0.0 (0.0..0.1) | 0.0 (0.0..0.1) |
| harness_fault_call_dirs_are_never_shared | 0.0 (0.0..0.1) | 0.0 (0.0..0.0) |
| init_products_are_grouped_from_a_trace_of_their_own_build | 0.0 (0.0..0.0) | 0.0 (0.0..0.1) |
| harness_private_oracles_are_never_shared_and_go_when_dropped | 0.0 (0.0..0.1) | 0.0 (0.0..0.0) |
| harness_bounds_table_holds_exactly_the_bounds_the_tests_read | 0.0 (0.0..0.0) | 0.0 (0.0..0.1) |
| harness_bounds_parser_refuses_touching_unsorted_and_malformed_rows | 0.0 (0.0..0.0) | 0.0 (0.0..0.0) |

## Step 2: the candidates

| candidate | (a) step-min/gate | (b) wall where it is the tail | tests less? | verdict |
|---|---|---|---|---|
| 1. build once, share across the phases | ≤ 0.1 | ≤ 7 s/pass | no | **FAIL** |
| 1b. take the 4 traces from the build's trace-at-build | 1.4 | ~75 s/pass (keke idle) | **yes** | **FAIL** |
| 2. split: the pad matrix + one test per traced mode | ≈ 0 (+~2% dup) | ~-63 s/pass keke idle; ~-174 s/gate at CI scale | no | **PASS by (b)**; brief |
| 3. native pass: only harness-dependent tests | ≤ 0.8 | ≤ ~70 s native | yes (needs RULING) | **FAIL**; not recommended |
| 4. (new) a cheaper tracer | ≤ 1.4 on this test (more if the build gains) | up to ~70 s/pass | no | **measure first**; planning brief |

**1. Build once and share across the phases: FAIL.** The phases are links that differ by design (the pad is the
input), so the link itself cannot be shared. What can be shared is cheap: page_faults.c's compile (about 0.3 s of
each of 15 links) and the 8 pre/cold links that `init_zero_fault_calls_hold_at_every_text_phase` repeats in its own
process (nextest runs each test as a process, so sharing needs an on-disk cache keyed by its inputs). That is ≤ ~7
test-s per pass, ≤ 6 step-s by (a). The expensive part, the traced tail, already runs once (one link, independent of
the pads). Variant 1b, reusing the build's own trace (trace-at-build already traces every page_faults mode with the
same tracer), would save the 75 s. It would also check the grouping against the trace that produced it. That is a
circular check: it loses exactly what GATE-HONEST-METRICS (#8133) made this test check, so it tests less. FAIL.

**2. Split the test so nextest runs the parts in parallel: PASS by (b), FAIL by (a).** Parts: (i) the pad matrix as
it is (14 links, the section checks, the cross-pad fault equality, the FORK_BOUND check: 12.8 s on keke), and (ii) one
test per traced mode (true, locale, tool, fork). Each runs its own unpadded link (0.6 s), plus `canon_host.sh` for
locale/tool (2.6 s), and its gdb trace (18.5-22.1 s); each reports its own "outside the hot group" lines. Every check
stays and every mode is still traced; only the diagnostic "N functions ran" line becomes one line per mode. Test-s
grow by about 5 s (two more canon runs, three more links): ≈ 0 by (a). Critical path: 88.5 s → about 25 s on keke
idle (-72%). At CI scale (147 s main, 94 s native) that is about -106 s and -68 s, ≈ -2.9 min per gate where the test
is the tail of both passes. Evidence that it is the tail: 1-3 target gates (GATE-TREND-1210's recs.json; 12 of the 66
gates that selected the target had ≤ 5 targets). In them `test -p niji` steps were 63-191 s on mei and shiki and
532-599 s on keke, against 107-147 s for this test alone on mei's CI. The win is smaller (≈ 1.4 min) in a mei gate
with no native pass. Cheap, test-file only, nothing checked less: briefed as
`handoff/hot-text-products-cost/HOT-TEXT-TRACE-SPLIT.md`.

**3. Native pass runs only the tests whose result depends on the harness's C library: FAIL, RULING NEEDED, not
recommended.** For: the section checks read files only (pure layout), and the traces run gdb, a host program with its
own interpreter, on an inferior whose environment and stdin the tracer pins. Against: what crosses exec from the
harness (personality, rlimits, signal mask and dispositions, umask, cwd, open fds) is set by the harness's C library.
This target had 12 pass-2-only CI failures, all in one fault-count test
(`init_coreutils_shaped_program_stays_within_its_page_fault_bound`; TEST-REDUNDANCY-AUDIT T5, no verdict on catch vs
flake). So fault-count tests do depend on the harness. Dropping the long test from pass 2 drops its cross-pad fault
equality there: that is testing less. After candidate 2, the 4 trace tests could leave pass 2: about 80 native test-s
per gate, 0.5 step-min by (a), and no tail gain once the split is in. Below the rule; not worth a ruling now.

**4. A cheaper tracer (new; measure first).** It is 98% of each trace, it runs 4 times per pass here, and the build
runs the same tracer (trace-at-build: every page_faults mode plus the interpreter). The build's share of the `so`
step is **not measured** (no `step:` line names it). Known: `always-inserted` is already on, and kernel instructions are
6% of the test's total, so ptrace traffic is not the main cost. The cost is gdb/Python user time for 9,100 breakpoints.
The mechanism is not identified, so this is a planning brief (profile one trace), not a fix:
`handoff/hot-text-products-cost/HOT-TRACER-COST.md`.

## Not to redo
* The per-test numbers (scratch per_test_all.tsv, 13 CI logs) and the wrapped breakdown (wrap.tsv: one row per
  cc/gdb/bash/ld/nm/readelf call, with wall, instructions:u and task-clock). setpriv was wrapped but made no calls
  here (the probes did not take the archive path on keke).
* Story gate logs keep failures only, so per-test times for small selections exist only as step walls
  (GATE-TREND-1210 recs.json).

## Open questions
* Does the coordinator accept form (b) (tail wall) as meeting "≥ 2 step-min per gate"? By (a), nothing confined to
  this test can pass. If not, candidate 2 is a DO-NOT-BRIEF and only candidate 4 remains.

## INFORMATIONAL
* `init_prefixed_interpreter_trace_reads_no_host_file_and_matches_the_products_trace` took 519.3-540.3 s in 4
  consecutive-window CI main passes (ci-gate-37f164a30-1796898357, 855545555-1796900181, c664c66d1-1796902537,
  f05720426-1796908386) and 8-13 s in the other 9. It passed every time. Bimodal like that, it is waiting on something
  (a timeout or a lock), and each occurrence costs about +520 test-s, more than the long test. Worth its own look (no-flakes rule).
* GATE-TREND-1210's step-min is CPU share (test-s × host factor). It ranks targets by work, not by tail, so a single
  long serial test is under-counted in small gates. Worth saying wherever step-min decides a story.

## Exact next step
Submit HOT-TEXT-TRACE-SPLIT (stacked on HOT-TEXT-COUNTS-ON-PASS, same file) if form (b) is accepted. Submit
HOT-TRACER-COST either way.
