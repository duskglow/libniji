# HEAP-MUTATION-CAMPAIGN: handoff

Branch `task/heap-mutation-campaign` (from origin/next 70c0bf170). Build role mei `~/w/s1`. Tests only: no production
code changed (no test exposed a bug, so no decision or ERRATA row changes).

## The campaign

63 mutants of the heap fast path in `crates/rt/src/heap.rs`: `alloc_fast`, `alloc_hint`, `alloc_small`, `alloc_group`,
`free_word` / `freed_into` / `all_free`, `refill`, `collect`, `after_free`, `free_slow`, `free_remote`, `free_hint`,
`free_seg`, `take_slab` / `grow_segment` / `take_held` (with fix 1 of LOCALE-ADDRESS-SPACE-2), `locate_in`, `live_bits`.
All are judged by the heap's direct test target, `cargo test -p niji-rt --test heap_and_sync`, through `cargo xtask plants`.
The plants file with each plant's verdict and catching test is `handoff/HEAP-MUTATION-CAMPAIGN-plants.txt`.

* Run 1 (job `heap-mutation-campaign-plants1`, existing tests): 40 CAUGHT, 19 SURVIVED, 4 WARN-NO-MSG. The 4 WARNs
  were real catches: the test process ended through the watchdog's exit or a failing test without printing
  `test result: FAILED`, which the run-1 `msg:` pattern required. Run 2 matches `FAILED|panicked at|WATCHDOG`.
* Run 2 (job `heap-mutation-campaign-plants3`, the 6 new tests, 3 mutants declared equivalent): 59 CAUGHT,
  0 SURVIVED, 3 EQUIVALENT, 1 WARN-NO-MSG. The WARN is rf-no-unlist: the fuzzer loops on a corrupt partial list, and
  its watchdog exits the process (status 101). The `WATCHDOG:` line it prints is captured with the test's output and
  lost when it exits, so no test is named. It is a real catch (also caught in run 1). Job `-plants2` stopped before
  its plants step: plain `cargo clippy` does not build `niji-boundary`, which needs the cfgs `cargo xtask clippy` sets.
  The new tests passed in that job (37 passed). `cargo xtask clippy` is clean: job `heap-mutation-campaign-clippy`.

## Survivors of run 1, triaged

Gaps (16), each now caught by a new test in `crates/rt/tests/heap_and_sync.rs`:

| mutant | what it broke | new test |
|---|---|---|
| ah-hint-word, as-no-hint, ag-no-hint, ag-cap, sg-no-freed-into | the hint does not follow the slow path, `alloc_group` or a `free_seg` free; `alloc_group` serves only sizes up to 64 (each sends malloc to its slow path; D-3.16) | `the_fast_paths_follow_each_free_and_each_filled_word` |
| ah-no-slab-hint | a current slab never takes back a slab-hint word a slab 32 slabs away overwrote (free leaves its fast path) | `a_current_slab_takes_back_a_slab_hint_another_slab_overwrote` |
| rf-no-partial, fs-full-list, afr-list, rf-no-collect | partial slabs, frees into full slabs or remote frees are not reused before a new slab (memory growth) | `freed_blocks_are_reused_before_a_new_slab` |
| fr-free-block, co-hit, afr-pinned | a remote free of a block that is not live is accepted; a remote bit for a block that is not live is counted as a free (a slab with a live block released); a pinned slab is released (a stray remote bit then refuses a later valid free) | `a_free_racing_a_remote_free_of_the_same_block_keeps_the_slab_consistent` |
| co-cur | remote frees collected into the current slab do not restart its search (blocks unused until a later free) | `remote_frees_collected_into_the_current_slab_are_reused_first` |
| fh-tail, li-tail | a pointer to a slab's tail (where block `SLAB / size` would start) is accepted by `free` and `usable` | `a_pointer_past_a_slabs_last_block_is_invalid` |

Equivalent (3), declared `equivalent:` in the plants file:

* fw-keep-groups: `free_word` stops clearing groups it found full; the next scan rescans them and returns the same
  lowest free word. Only a cost; no test can tell without counting instructions.
* afr-cur-all-free: `after_free`'s current-slab branch is unreachable: `free_slow` returns before calling it for the
  current slab, and `collect` `continue`s before it. INFORMATIONAL: the branch could be removed (not done here: the
  story changes no production code).
* ag-no-cur-check: `K_FREE` is zero whenever `K_CUR` is zero (`refill` runs after `free_word` returned `None`, which
  zeroes it; a new cache's words are zero), so `alloc_group` finds nothing in the stale record.

## Proof

* Plants: `heap-mutation-campaign-plants3` (mei), the run-2 summary above; run 1 `heap-mutation-campaign-plants1`.
* Gate: `heap-mutation-campaign-gate` (mei, `cargo xtask affected --run` under `~/bin/gate 16G`) on the final head.

## Next

Nothing open for this story. Not done: mutants of `crates/boundary/src/heap.rs` (`malloc_entry`, `free_entry`,
`malloc_general`, `free_general`): they only order the same calls, and their tests need the products.
