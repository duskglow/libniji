# FORK-TRACE-FOLLOW-FLAKE

Branch `task/fork-trace-follow-flake` (from next 845572c1d).

## Cause (from the failing message itself, not a missed fork)

`hot_text_products::init_fork_trace_follows_the_child_in_every_class_run` parsed the tracer's
`trace_gdb: class <c>: N fork(s) followed` lines from gdb's stderr. The traced `page_faults fork` shares that stderr.
gdb follows the first fork child and detaches the parent, which keeps running and prints its fault line with two
`fprintf` calls (`fault_count.h`: "faults N", then " major M\n", two writes on purpose, for the traced layout). The
tracer's class line can land between the two writes, so it no longer starts a line and the class looks unfollowed.
The 12-14 keke failure (dl-lazy-start-cost-forkrep, run 1) shows this in its tail (the test prints it newest first; here oldest first):
` major 0 | trace_gdb: class base: 1 fork(s) followed | node count ... | faults 2 major 0`. The base-erms line is
missing and the parsed list is `[("base", 1)]`: base-erms's line started with "faults 2". The fork was followed.

## Fix (D-X.283)

- `tools/hottext/trace_gdb.py`: `report(line)` writes the lines a caller parses (the per-class fork line, the
  node-count line) to stderr as before and, with `HOT_TEXT_REPORT=<file>`, to that file. The tracer truncates the
  file at start and opens it for each write, so the program never holds it.
- The test sets `HOT_TEXT_REPORT` per trace and parses the file. Its checks are unchanged: each class followed at least
  one fork, the run succeeded, and the two forkmt lists are equal.
- regen.sh is unchanged. It reads the node-count line from the log of a `page_faults true` trace (no fork), where
  the program has exited before the line is written. The same stream is shared there, but it cannot interleave.
- The probe is unchanged. Making its report one write would change the traced set (fault_count.h's comment).

## Proof (keke, role n1)

- Base, synthetic load (one busy loop per job CPU, 6): `fork-trace-follow-flake-baserep` (kind baseline), 0 failures
  in 11 runs, stopped by me after run 11 (rc 143) to free the role. Under this load the race was rare. The 12-14 keke
  failures were the first run after a products build (2 of 3 such runs, counting my base run 1, which passed; 0 of 17 later runs).
- Fixed head: `fork-trace-follow-flake-rep` (kind test), 40 runs under the same load, 0 failures (host load 12-14 of 60 threads). N=40 was chosen from the 12-14 rate (2 failures in about 25 runs on keke: about 3 expected in 40). Under my load the base run showed no failures in 11 runs, so these repeats alone do not discriminate. The proof is the cause read from the failure message plus the plant: the parsed file holds only tracer lines.
- Plant `report-stderr-only` (the tracer's lines reach only the shared stderr): CAUGHT (`fork-trace-follow-flake-plants`).
- Gate `fork-trace-follow-flake-gate`: ok (affected: ok, 1171 s). Precheck GREEN (38 checks).

## Open / next

- None. If a "followed no fork child" failure comes back, it is a real miss: the report file has no program output.
