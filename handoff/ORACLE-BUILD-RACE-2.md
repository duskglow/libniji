# ORACLE-BUILD-RACE-2

Branch task/oracle-build-race-2 (on task/oracle-build-race). Continues ORACLE-BUILD-RACE (see its handoff).

Done (review CR-ORACLE-BUILD-RACE-R1, the one blocking finding):
- oracle_freshness::a_program_being_run_is_never_rewritten_in_place cannot hang: the runner and the rebuild loop each
  set a flag from a drop guard, so a panic on either side ends the other (std::thread::scope no longer waits).
- Overlap no longer depends on scheduling: rebuilds begin only after the runner's first completed start (a counter,
  bounded by a spin count) and go on, past 40 rounds, until 5 more starts ended during them (cap 400 rounds); fewer fails.
- Also: dropped the story ids from the test comments and pointed heap_meta_products::build at support/oracle.rs's
  module doc (review follow-ups).
- Plant oracle-write-in-place (handoff/ORACLE-BUILD-RACE-2-plants.txt): CAUGHT in 1 s.

Not done (review follow-ups, not blocking): a static check forbidding a raw `cc -o` into target/test-oracles in tests;
hot_text_products and the s01/s02/s07/s12 runners use per-process names with raw cc. The earlier Cause paragraph
(two tests, one path) is not established: the two failing tests build different names; the concurrent writer on the
CI train is still unexplained. Recommend a story to find it from the train log.

Next step: none for this story.
