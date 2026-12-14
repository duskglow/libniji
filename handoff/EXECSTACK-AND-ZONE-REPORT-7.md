# EXECSTACK-AND-ZONE-REPORT-7 handoff

Branch task/execstack-and-zone-report-7 (on -6's branch).

Cause of the CI red (release start-up layout windows): the zone verdict retry, the /proc user-namespace
reads and the report were inline in `read_open`, and the execstack report path-building was inline in
`fragment_lists`, so they entered the hot group and pushed forkmt/forkmt-parent/tool to 3 windows and strings to 1.

Done: `refused_zone_stands` (time.rs) is `#[cold] #[inline(never)]` and holds the retry (real user, then host owner),
the report and the quiet-refusal rule; `read_open` keeps only the root-only verdict on the accept path.
exec_stack.rs: `report` and the new `report_fragment` are cold. No budget changed.

Evidence: `NIJI_FULL_PROFILE=1 cargo xtask so` + `NIJI_FULL_PROFILE=1 cargo xtask nextest --test hot_text_products`
green (47 passed; layout contracts incl. WINDOW-BIN-BYTES ok, 9 window bins; start-up fault rows unchanged: both
LOCALTIME rows 1259 of 1259). Direct gate: green except two corpus tests in niji-products that found
target/niji/libc.a missing mid-run (an environment race with my release build in the same role, not code); both
rerun alone green. Plants (10): 9 caught, 1 equivalent.

Not done: the reviews' non-blocking notes, for a follow-up story: FIFO O_NONBLOCK on TZ=:file (time.rs read_zone);
the `size > FILE_LIMIT` check after the verdict cannot be true (FILE_LIMIT equals Kind::Zone's bound; derive one from
the other); open_dir's duplicate directory rule (dir_trusted beside dir_refusal) and the inline Stat-to-Identity copy in
exec_stack.rs `report`, whose doc still cites a story id; no plant on load()'s secure-directory choice; the host-owned
zone file case of time_load runs only in a user namespace, so the gate skips it.
Not redone: nothing else. Next step: none; CI confirms the release step.
