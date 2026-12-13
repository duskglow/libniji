# GATE-LONG-TESTS-4: fork_map workers hand their compile cache records back

Branch `task/gate-long-tests-4` (stacks on `task/gate-long-tests-3`; carries all of it). Decision D-X.270 (extended).
Plants: `handoff/GATE-LONG-TESTS-4.plants` (4). Earlier record: `handoff/GATE-LONG-TESTS-3.md`.

## What this run fixed (the one blocker of CR-GATE-LONG-TESTS-3-R2)

`header_probe.fork_map` ran each item in a forked worker that never wrote its compile cache records, so every result and
count from form.py's object runs was lost: form stored nothing, reused nothing on a warm run, and the guard test passed
because cold and warm runs both read `[0, floor]`.

| change | where |
|---|---|
| a worker returns `unit_cache.take()` (its new results, uses, counts, their dep sets) with each result; the parent `give()`s them to its own records, which the fork_problems child writes as before | `spec/tools/header_probe.py` fork_map, `spec/tools/unit_cache.py` Store.take/give |
| a forked child's records start empty (`os.register_at_fork` in `install`, `Store.forked`): the parent's are not handed on twice; the parent's new results stay found as stored ones; the child gets a new lock | `spec/tools/unit_cache.py` |
| guard test: a gcc and g++ first on PATH note each compile they start (counted outside the cache under test); a cold run counts every compile it started (ran <= started <= ran + not cacheable), a warm run starts none beyond the floor. (`ran > 0` alone was not enough: P5 and form's own non-worker compiles give 8 even with every worker record lost, plant run 1) | `xtask/src/headers/slices/s12.rs` header_check_cache_follows_the_form_probes_inputs |
| self-test: fork with one new result held; the child takes only its own (1 result, 1 run), the parent holds both after give, counted once, and reuses the child's from the store | `unit_cache.py` self_test (run by `unit_cache_self_test_passes`) |

The fork hook also applies to header_check's fork_problems children (they used to inherit the parent's pre-fork
records and write them again in their shard). In the runs measured the parent held none at the fork, so the summary is
unchanged there.

## Measured (shiki, alone, `header_check.py --only "form macro probe"`, cache on, wall s)

| run | wall | cache summary |
|---|---|---|
| cold (new store) | 69.7 | 0 reused, 9112 ran (9096 stored) |
| warm | 16.8 | 9096 reused, 16 ran (0 stored) |
| cache off | 61.6 | |

Cold and warm output equal. Before this fix a warm run was a cold one (~70 s) and printed `0 reused, 0 ran`.
The 16 runs that ran again on the warm run are runs the cache does not store (as before this change); not looked into.

## Jobs (shiki, role sh3, head cb9d63264)

- gate-long-tests-4-gate2: direct gate green (10 suites, 987 tests).
- gate-long-tests-4-plants2: 4 of 4 CAUGHT (`handoff/GATE-LONG-TESTS-4-plants.txt`).
- Superseded: gate-long-tests-4-gate (stopped: the D-X.270 edit came after it), gate-long-tests-4-plants (an older
  head; fork-map-records-dropped SURVIVED there, which led to the started-compile count).

## Open / next

- Not done (review notes, ruled not blocking): worker count via header_check's `cpu_budget()`; a test that another
  thread's read cannot split a getpass line; the release note's "faster" claim for libniji-started threads; an `init`
  plant in form.py; macro_order's redundant `- {n}`; `_FORK_WORK` nesting not checked.
- Workers' own Python CPU is not in the cache's `python processes` statistic (only shown with
  NIJI_HEADER_CHECK_CACHE_STATS=1).
- Owed from GATE-LONG-TESTS-3: pass 1's tail on the first CI gates after landing.
- Do not redo: the fork_map record hand-back; the GATE-LONG-TESTS-3 items its handoff lists.
