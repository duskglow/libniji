# ORACLE-BUILD-RACE-3

Branch task/oracle-build-race-3 (on task/oracle-build-race-2). Continues ORACLE-BUILD-RACE-2 (see its handoff).

Done (review CR-ORACLE-BUILD-RACE-2-R2, two blocking findings):
- The test program prints the round (V) on stdout and exits 0; the runner and the final check parse stdout, so no
  round can wrap in an exit status (cap stays 400).
- The wait for the first start blocks on an mpsc channel: the runner sends after its first completed start, and its
  drop on any panic releases the builder. No spin and no scheduling-dependent bound remain in the test.
- Plant oracle-write-in-place: CAUGHT. Repeat 30/30 and the direct gate green.

Not done (follow-ups from earlier reviews, unchanged): a static check forbidding a raw `cc -o` into
target/test-oracles in tests; the concurrent writer behind the CI train failure is still unexplained.

Next step: none for this story.
