# LOCALE-FILES-TRUST-6 handoff (TF-5, leg 10: the release-profile layout red, tool mode now 2/2)

Branch task/locale-files-trust-6 (continues task/locale-files-trust-5; trust code approved there, this story is layout only).
Head: see handoff/reports/LOCALE-FILES-TRUST-6.json. Role keke:~/w/n2 (jobrun labels start `locale-files-trust-6-`).

## Decision in force (a tooling change, not a budget change)
The code cuts on the locale accept path gave nothing (so8: Mapper::map 850 -> 853 B; bin 2 unchanged at 61579 B),
so they were reverted. The cause was in the planner (xtask/src/bins.rs `put`): the `{tool}` group (5448 B) fit no bin that
already counts `tool` (bin 0 and bin 2 each short of room) but fit bin 1, which does not, so `tool` opened a third
window. `spread` now places a group across the bins that already count every one of its modes (longest prefix that fits
each, list order; all or nothing; a bin that holds it whole is unchanged) before the group may add a window.
Result (so9, release profile, `NIJI_FULL_PROFILE=1`): `windows per mode ... tool 2/2`, every other mode unchanged,
every bin and start-up budget ok, "start-up first claim: held". Bin 0 headroom is now 56 B (WARN near the edge,
not a failure); bin 2 831 B. No budget was raised (R2). One unit test added (bins.rs) and two plants.

## Do not redo
The trust code; the diagnosis; the planner change and so9. A model of the plan outside the build is useless
(alignment): measure with the `so` job.

## Open
- The planner change touches every layout build: it only acts when a group would otherwise add a window to a mode;
  the so9 line shows no other mode moved. A maintainer may want to look at it as a tooling change (RULING optional).
- Bin 0 is at 56 B headroom; the next code growth in a bin-0 mode will show the WARN first.

## Next step (if jobs are not green)
Read ~/logs/locale-files-trust-6-{gate,plants}.log on keke; then `NIJI_FULL_PROFILE=1 cargo xtask nextest --test
hot_text_products` and `cargo xtask test` were still to run on the final head (see the report's jobs).
