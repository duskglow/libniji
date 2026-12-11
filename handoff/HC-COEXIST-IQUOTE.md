# HC-COEXIST-IQUOTE handoff

Branch `task/hc-coexist-iquote` (from origin/next ad645802e). Jobs on keke n1: `hc-coexist-iquote-gate` (direct tier),
`hc-coexist-iquote-plants` (handoff/HC-COEXIST-IQUOTE.plants, 3 plants).

## What changed

* `spec/tools/header_checks/iquote.py`: when the include directory ships `linux/prctl.h` (a coexist tree such as
  niji6-dev, which carries the kernel UAPI headers), only case A runs and the check prints
  `NOTE iquote: case B skipped: <inc> ships the kernel UAPI headers (linux/prctl.h)`. Case A then uses the host's
  kernel dir if it has one, else only the tree. The tree and system runs are unchanged.
* `spec/tools/header_check.py`: when any unit failed, prints `header_check: FAIL by check: <check> <n>, ...` just
  before `header_check: N failed of M`. Checks are named as follows: a module's or fragment's problems by its name
  (`iquote`, `s08.d/40-rseq`), the slice table's problems as `slices`, and units by their title's first word (`P5`,
  `P1`, `levels`, ...). The line matches the snapshot's `^header_check: ` result pattern and fits in the hc step's
  `tail -n 3`, so the kit's `head -n 10` cut can no longer hide a check.

## Tests

* New `iquote_check_fits_the_tree_and_a_coexist_tree` (xtask, headers::slices::s12::tests) runs the check on
  libc-include/ (both cases, 0 failed) and on a copy with the host's linux/, asm/ and asm-generic/ added (B skipped,
  NOTE printed, 0 failed). Hosts without kernel headers skip it with a printed reason.
* `header_check_parallel_prints_the_serial_result` was extended. The by-check line must name the rseq module first
  (with its count) and P5, and its counts must add up to the FAIL lines.

## Not done / open

* The snapshot kit's hc.sh lives on the hosts, not in the repo. The release agent may print the new by-check line
  for each tree, or drop the `head -n 10`. Not changed here.
* Drop the kit overlay `hcfix/iquote-coexist.diff` once this lands.
