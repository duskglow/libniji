# SNAPVAL-TEST-ORPHAN: snapshot validation tests leave no process behind

Id: SNAPVAL-TEST-ORPHAN
Kind: code
Priority: 52
Size: S
Host: -
Model: opus
Effort: medium
BUDGET: 50 tool calls / 90k
Premise: 12-03 (SPINUP-BACKLOG G7): a fake jobrun from tools/snapshot/test_validate.py (`snap-t-a-1`) looped on `sleep 0.05` on the Skylake-SP CI host for 2.5 days after its tmp dir was gone, until it was killed by PID. On next 611a2680a, `test_start_returns_while_the_job_runs` (test_validate.py:511-527) still writes a fake jobrun that loops until the file `go` exists. The test writes `go` only after the 60 s join, and the removal of its tmp dir can win the race. Once it does, the loop never ends.

## The change

Make the fake jobrun bounded and owned. It exits when its directory is gone, or after a bounded number of iterations. The test starts it in its own process group and ends that group in tearDown (or addCleanup). Check the other fakes in the tools/snapshot/ tests for the same shape. Plant: restore the unbounded loop and show that the test (or a leak check) fails.

**Deliverable:** a branch on next, the affected gate, plants.

**JOBS:** gate (direct tier), plants on new or changed code.
First line of the hand-back: COMPLETE:, INCOMPLETE: or DO NOT LAND:.
