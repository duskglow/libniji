# SEGMENT-GAPS-CLOSED-3

Branch task/segment-gaps-closed-3, continues SEGMENT-GAPS-CLOSED-2.

Done (review CR-SEGMENT-GAPS-CLOSED-2-R2, one blocker): plant ro-segment-old-rule now keys on the current error text; the whole plants file reran on the final head, 9/9 CAUGHT, 0 WARN. SEGMENT-GAPS-CLOSED-2 handoff sentence corrected. No code change, so no gate rerun (precheck green).
Plants (job segment-gaps-closed-3-plants on shiki, role at c24c33a49, code-identical to the final head; results.txt
was not committed as handoff/SEGMENT-GAPS-CLOSED-plants.txt). Caught by `so::tests::startup_group_first_keeps_one_read_only_segment_at_every_text_size`:
libc-lead-no-pad, gap-check-blind, ro-segment-old-rule, lead-check-blind. Caught by
`so::tests::interp_ro_phase_errors_names_rodata_off_the_text_phase`: ldso-phase-check-blind. Caught by the products
build itself (`cargo xtask so` refused the mutant before the plant's command ran): ldso-lead-no-pad,
gap-check-no-page-round ("the image has a gap"), libc-link-no-lead, ldso-link-no-lead ("not PROGBITS A").

Not done (review notes of rounds 1-3, non-blocking; the full list, so none is lost):
- factor the readelf `-SW` section-row parser (ro_lead_errors, interp_ro_phase_errors and the older copies in checks.rs);
- rename the two tests naming the old rule (touches D-X.288 tests field and plants rows);
- reword the garbled comment at checks.rs:368 ("with no input no read-only flags");
- build the libc fragment's lead line from ro_lead_section() so the lead is spelled once (it is spelled in RODATA1_FIRST too);
- call check_segment_gaps at the ld.so call site instead of inside check_interp_ro_phase, as libc_so.rs does;
- read_only_segment_errors' doc says only the zero lead precedes the group; the check is address arithmetic only;
- a fixture test for segment_gap_errors over the read-only -> RW join and an overlapping PT_LOAD;
- run readelf once per flag on libc.so.6 (check_read_only_segment and check_segment_gaps each run both);
- build_so_only is 254 lines (D-X.233 threshold): move the lead wiring out at the next touch of so.rs.
Next step: none; land.
