# EXECSTACK-AND-ZONE-REPORT-4 handoff

Branch task/execstack-and-zone-report-4. Fixes the review's one blocker (secure TZ confinement proof lost on an ordinary-user gate).

- Faulty (niji-kernel testing) gains `owned_by(uid)`: `fstat` reports that owner. The sys_shape! macro in sys.rs does the per-method shaping.
- time_load.rs s23_6_c_2 secure half now runs on Faulty(CSys).owned_by(0): read names are read, refused names refused, on any user. The non-root branch is gone.
- Plants (handoff/EXECSTACK-AND-ZONE-REPORT-4-plants.txt): trusted_name always true, `..` check broken, outside-dir allowed: 3 CAUGHT.
- Not done (coordinator: only the blocker): the review's notes (D-X.281 text, stale plant in -plants.txt, extra reports for non-regular files, /proc read order).
- Next: nothing blocking; the notes above are candidates for a later leg.
