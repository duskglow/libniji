# SEGMENT-GAPS-CLOSED-3

Branch task/segment-gaps-closed-3, continues SEGMENT-GAPS-CLOSED-2.

Done (review CR-SEGMENT-GAPS-CLOSED-2-R2, one blocker): plant ro-segment-old-rule now keys on the current error text; the whole plants file reran on the final head, 9/9 CAUGHT, 0 WARN. SEGMENT-GAPS-CLOSED-2 handoff sentence corrected. No code change, so no gate rerun (precheck green).
Not done (review notes, non-blocking): factor the readelf row parser, rename the two tests naming the old rule (touches D-X.288 tests field and plants rows), reword the garbled comment at checks.rs:368.
Next step: none; land.
