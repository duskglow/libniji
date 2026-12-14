# EXECSTACK-AND-ZONE-REPORT-6 handoff

Branch task/execstack-and-zone-report-6 (on -5's branch).

Done (the four items of the coordinator's leg):
1. Fault bound (#12523): `read_open` now asks the real user first (no /proc) and reads overflowuid / uid_map (stack buffers, no heap) only when that refuses and the process is not secure. Re-measured on the same host: still 39 faults in `unshare -r` (36 on next); the cost is the two /proc reads, so LOCALTIME_RATIO and LOCALTIME_MKTIME_RATIO are re-based 1162 -> 1259 with the reason next to the rows and in D-X.281. Outside a namespace the probe is 37 on both trees (carried from -5's perf fault maps; not re-measured this leg). "At most once per process" is not met literally and no cache was added: the reads are made once per zone load whose file is neither root's nor the real user's (once per process for a program that loads one zone, as the probe does; again for each later TZ change or new file version).
2. D-X.281 rewritten: quiet refusals, user-namespace owner rule, niji-trust, the unmapped_owner tests.
3. `read_open` doc and comment match the code; `read_small` renamed `read_proc_text` (health check).
4. docs/release-notes.d/EXECSTACK-AND-ZONE-REPORT-5.md added.
Also: time_load `zone_file_takes_the_trust_verdict` covers a host-owned system zone file in a user namespace (skips with a message outside one); plants file `EXECSTACK-AND-ZONE-REPORT-6-plants.txt` (9 caught, 1 equivalent: the secure guard is redundant with the verdict).

Not done: the review's non-blocking notes (FIFO O_NONBLOCK on TZ=:file, open_dir duplicate rule, load() secure-directory plant).

Flake note: gate runs 2 and 3 were killed at the 16G limit (rc 143, no test failure) and run 4 failed `init_fork_trace_follows_the_child_in_every_class_run` (a gdb-trace test, passes alone 3/3); gate5 (24G) green.
