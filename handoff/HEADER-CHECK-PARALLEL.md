# HEADER-CHECK-PARALLEL: header_check.py runs its units in parallel

Branch `task/header-check-parallel`, based on next `d6277baf0`. Role keke:~/w/n1 (Zen 1, EPYC 7551).

## What changed

* `spec/tools/header_check.py`: the main units, the clang P5 units and the P8 units are jobs in one thread pool
  (each job writes its file, runs the compiler, judges the result). Each slice module's `problems(ctx)` runs in a
  forked process of its own, with its stdout captured to a file. All of them start together. Results are printed
  after everything has finished, in a serial run's order: module output and problems in module order, then units,
  clang P5, P8, then the count. `--list` is written in unit order.
* The budget is `cpu_budget()`: the affinity mask (gate slots pin with taskset), lowered to cgroup v2 `cpu.max` of the
  process's cgroup and its ancestors. `limit_compilers(n)` wraps `subprocess.run` with a token pipe, which caps the
  compilers running at once across the pool, the forked modules and the modules' own 16-thread pools (form, dup,
  aliases, tgmath, s13.d). `--jobs N` lowers the cap; `--jobs 1` runs one compiler at a time.
* What is checked is unchanged: same units, same titles, same work-file names (`<cid>-<i>.c`, `p8-<n>.c`,
  `clang-*-<i>.c`), same FAIL/NOTE text.
* New test `header_check_parallel_prints_the_serial_result` (xtask/src/headers/slices/s12.rs, beside the existing
  one; 36 s). It plants an `#error` in a copy of `<sys/rseq.h>`, runs `--only` with `--jobs 1` and `--jobs 4`, and
  checks: equal output and list; configuration and unit order; rseq problems first, units next, clang last; the count
  and exit status; `gcc`/`g++` wrappers on PATH that count running compilers never see more than `--jobs`.

## Pool vs one test per slice (brief item 2): pool

Profile of next's serial run (keke, cProfile, 1002 s): module `problems()` 355 s (form 180, s11/tgmath 101,
s13.d/90 41, dup 15, aliases 11), main units about 550 s (26874), clang P5 68 s, P8 15 s. Two of those costs belong
to no slice: form's and tgmath's `problems()`. So a per-slice split leaves them as long poles and needs a slice
filter in the script. One pool that overlaps everything reaches the CPU-bound floor (about 2000 CPU-s), so the xtask
test stays one test.

## Measurements (keke, not the Skylake-SP CI class; whole script, `python3 -I spec/tools/header_check.py`)

| run | CPUs (taskset) | wall s (3 runs) | median |
|---|---|---|---|
| next (serial script) | 4 | 1049.3, 1049.4, 1056.7 | 1049.4 |
| this branch | 4 | 506.5, 507.9, 513.6 | 507.9 (-52%) |
| this branch | 16 | 141.1 (1 run) | |

All 6 four-CPU runs ran at the same time on disjoint CPU sets, so before and after had the same conditions. The
4-CPU result is at the CPU floor. The CI host's gate slot is wider, so its gain is larger (16 CPUs: 141 s).

Identity: next's script against this branch's, lists and stdout (work/tree paths normalised) identical on next's head
(26874 units, 0 FAIL, 1698 NOTE lines; 3 pairs and the 16-CPU run) and on a head with `EOF`'s macros.tsv value
planted to -2 (156 FAIL lines, identical in text and order). Job `header-check-parallel-proof`, outputs in
keke:/dev/shm/claude/HEADER-CHECK-PARALLEL/proof1/ (summary.txt).

## Not done here, next step

* Full gate wall before/after: no FULL gate by agents (owner 11-19). Before: ci-gate 36.1 min (n=7, trend alert).
  After: read off the CI train once this lands. Expected about -4 to -6 min, the in-test wall on the CI slot.
* Modules still size their own pools with `min(16, os.cpu_count())`. The token cap keeps them inside the budget, but
  on a slot wider than 16 CPUs, form's pool (its 180 s serial share) could use more. A one-line follow-up per module
  if the CI numbers show form as the long pole.
