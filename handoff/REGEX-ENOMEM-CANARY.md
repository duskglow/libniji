# REGEX-ENOMEM-CANARY handoff

Branch `task/regex-enomem-canary` (from next 33afa152e). Change: `crates/boundary/tests/regex_enomem.rs` only (plus
plants file `handoff/REGEX-ENOMEM-CANARY-plants.txt`).

## What failed
Canary train 1148 (next 33afa152e), gate log `mei:~/logs/ci-gate-33afa152e-1796803428.affected.log`: one failure, in
the `tests-native-nextest` step (the native pass: test binaries run under libniji's ld.so and libc.so.6). Line 13785
is nextest's end-of-run summary repeating the same failure (1911/4886), so it failed once, not twice. The pass-1
(host) run of the same test passed (line 3843).

## Evidence (mei, instrumented scratch copy of the test, never committed)
- Under `RLIMIT_AS = size + 6 MiB` the first failing compile is at 256 units (3 KB of pattern) in 1728/2000 native
  runs, at 512 in 79 and at 1024 in 193. With the test binary's own heap (pass 1) it is at 32768 units (384 KB)
  every time. After the native failure the process sits ~6.0 MiB above its base, so the heap's reservation steps
  (16 MiB segments grown in 2 MiB steps, a 256 KiB slab per new class, kept large blocks) set the edge, not the
  program's size.
- "Twice the first failure" (512 units natively) is therefore not past the edge for certain: the failed compile
  releases its work, and the heap's state, not the pattern, decided the first failure. Not reproduced in 2200
  direct native runs (40-way parallel included) or 21 native-pass runs, so the mechanism of the one gate failure
  (exit 12: a 2x compile that did not answer REG_ESPACE) is inferred, not observed.
- The suspect heap commits were not bisected: the failure did not reproduce at all on the suspect head, so a
  bisect could not discriminate.

## Decision (test side)
The repeated failures use at least `PAST_EDGE_UNITS = 1 << 16` units (twice the size that first fails when the
program's size decides), so they are past the edge whatever the allocator holds. What the test proves is unchanged:
the first failure and every repeat answer REG_ESPACE, ten repeats do not grow the process, a small pattern still
compiles and matches under the limit. Exit 12 now prints the code it got. The past-edge pattern's text is made
before the limit goes on: the first revision made it after, and in a libniji process the first failure leaves the
process at its limit, so the 786 KB string itself could not be allocated (native pass 20/20 aborted, job
regex-enomem-canary-native20, on e95cd4f3e). Plants: 2/2 CAUGHT (handoff/REGEX-ENOMEM-CANARY-plants.txt).

## Open (informational, not done here: nothing wider in a release-blocker story)
- `Heap::map_large` (crates/rt/src/heap.rs) returns failure without first unmapping the calling thread's kept large
  blocks (up to 4 blocks / 64 MiB), so under an address-space limit `malloc` can answer NULL while the heap holds
  free mappings that would make the request fit. Candidate follow-up: on a refused mapping, drop the kept blocks
  and retry once (measure: first-failure size under the limit should move toward the program's real need).

## Next step
None for this story once the gate and plants named in the report are green.
