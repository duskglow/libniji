#!/bin/bash
# CI HOLD (GATE-HOST-QUIET 12-09, ruling #9613): with "1" in ~/slots/ci_hold, while a ci-gate-* line is in the queue
# (waiting or running) no other job starts on the host except CI/coordinator labels (ci-, merge-, b4N-, baseline-,
# *-calib-) and class U. Without the switch (absent, 0 or anything but 1) the queue decides exactly as before.
# GATE-TREND-1209: the gate's nextest wall grows ~5.6 s per unit of load1 from story jobs sharing the CI host.
# usage: bash vm/test_slots_ci_hold.sh [path/to/slots]   (no VM needed: a temporary SLOTS_DIR)
set -u
S=${1:-$(dirname "$0")/slots}
D=$(mktemp -d); trap 'rm -rf "$D"' EXIT
export SLOTS_DIR=$D SLOT_CLAIMS=$D/CLAIMS
echo 8 > "$D/N"; echo 6 > "$D/threads"; echo 7 > "$D/small_lane"   # cap 48, lane 7, pool 41 (the 48-core CI host)
now=$(date +%s); old=$((now - 6000)); new=$((now - 60))
fail=0
check() {  # check <name> <ticket> <expected decision>
  got=$(bash "$S" --decide "$2")
  if [ "$got" = "$3" ]; then echo "ok   $1"; else echo "FAIL $1: ticket $2 got '$got', want '$3'"; fail=1; fi
}
# line <ticket> <want> <W|R> <label> <class> <arrival> <cores> <size> [lane]: a state line (14 fields, as slots writes)
line() { echo "$1 1 $2 $3 $4 $5 $6 - - $7 $8 ${9:-0} 0 -"; }

# 1. the gate runs (12 cores), 29 pool cores free: a story gate (6) waits, the CI precheck (ci-) starts
gate_running() {
  line 4000 2 R shared:ci-gate-8a4f7ad91-1 N $old 12 L
  line 4001 1 W shared:story-b-gate N $new 6 N
  line 4002 1 W shared:ci-precheck-8a4f7ad91 N $new 6 N
}
echo 1 > "$D/ci_hold"; gate_running > "$D/state"
check "hold on: story job waits while the CI gate runs" 4001 0
check "hold on: a CI job still starts" 4002 "1 P"

# 2. the switch off (absent, 0, garbage): the same queue decides as before
for v in absent 0 yes; do
  if [ $v = absent ]; then rm -f "$D/ci_hold"; else echo $v > "$D/ci_hold"; fi
  check "hold switch $v: story job starts as before" 4001 "1 P"
done

# 3. hold on, no ci-gate line in the queue: story jobs start
echo 1 > "$D/ci_hold"
{ line 4100 2 R shared:ci-precheck-x N $old 6 N
  line 4101 1 W shared:story-b-gate N $new 6 N; } > "$D/state"
check "hold on, no gate queued: story job starts" 4101 "1 P"

# 4. the gate WAITING (its cores busy) holds too: a small story job that would fit beside it does not start
{ line 4200 6 R shared:story-a N $old 32 N
  line 4201 2 W shared:ci-gate-x N $new 12 L
  line 4202 1 W shared:story-small N $new 3 N; } > "$D/state"
check "hold on: gate waiting, a small story job does not backfill" 4202 0
check "hold on: the waiting gate itself still waits for its cores" 4201 0
# and once the cores are free the gate starts
{ line 4210 6 R shared:story-a N $old 20 N
  line 4211 2 W shared:ci-gate-x N $new 12 L
  line 4212 1 W shared:story-small N $new 3 N; } > "$D/state"
check "hold on: the gate starts when its cores are free" 4211 "1 P"
check "hold on: a story job beside the started gate still waits" 4212 0

# 5. a STARVED story job (priority by waiting time) is held, never the head: it cannot reserve cores ahead of CI jobs
{ line 4300 2 R shared:ci-gate-x N $old 12 L
  line 4301 6 W shared:story-big N $old 36 N
  line 4302 1 W shared:ci-instr-x N $new 6 N; } > "$D/state"
check "hold on: a starved story job is held" 4301 0
check "hold on: CI job behind a starved held job starts" 4302 "1 P"

# 6. small lane: an S-size story job does not start on the lane either
{ line 4400 2 R shared:ci-gate-x N $old 12 L
  line 4401 1 W shared:story-s N $new 3 S; } > "$D/state"
check "hold on: S job does not take the small lane" 4401 0

# 7. class U (urgent, with a reason) and coordinator labels are not held
{ line 4500 2 R shared:ci-gate-x N $old 12 L
  line 4501 1 W shared:story-hotfix U $new 6 N
  line 4502 1 W timing:baseline-x N $new 6 N; } > "$D/state"
check "hold on: class U story job starts" 4501 "1 P"
{ line 4510 2 R shared:ci-gate-x N $old 12 L
  line 4512 1 W timing:baseline-x N $new 6 N; } > "$D/state"
check "hold on: a baseline- (coordinator) job starts" 4512 "1 P"

# 8. a label that only CONTAINS ci-gate is not the gate (labels start with the story id)
{ line 4600 2 R shared:story-ci-gate-probe N $old 12 L
  line 4601 1 W shared:story-b-gate N $new 6 N; } > "$D/state"
check "hold on: story label containing ci-gate does not hold" 4601 "1 P"

exit $fail
