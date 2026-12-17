# PLANTS-LOCK-FLAKE handoff

Branch: task/plants-lock-flake. Code head: f1a802aac (gate plants-lock-flake-gate2; the plant ran on f3c21b8da, and since then only allow attributes changed) (the handoff commit sits on top).

## Cause (evidence)
- Neither suspect in the premise: std::fs opens every fd O_CLOEXEC already, and the test's copies dir is private (temp_dir/xtask-plants-tag-<pid>/warm).
- Real cause: flock belongs to the open file description. A child that another thread is spawning holds a duplicate of every fd from clone until exec, so a lock released only by closing its File outlives its holder by that window. The next take_warm in the same moment sees WouldBlock. Under load (a plants job beside the gate) the window gets longer.
- Measured on keke (plant lock-unlock, cause put back): 75 of 200 takes beside a thread spawning `true` found the copy busy. With the fix: 0 of 200 (gate plants-lock-flake-gate).
- a_busy_warm_copy_gives_a_cold_copy already had a retry-and-sleep loop for the same window. It is removed now.

## Decisions in force
- D-X.1011 (records/decisions/D-X/D-X.1011.toml) / XTASK-FILE-LOCK: every xtask file lock is so::FileLock (renamed from ProductLock), which unlocks (LOCK_UN) on drop before close. Entry points: so::lock_exclusive, so::lock_file_exclusive, so::try_lock_exclusive. Converted: warm-copy take_warm and fit_budget, product/native-pass/trace locks, the clock tests' CPU lock, and the pass2 lock test.

## Open
- Not enforced by a lint: a raw File::lock/try_lock elsewhere in xtask would compile (disallowed_methods is allowed in xtask for S8). A static tripwire is possible follow-up work.
- The brief's loop ran at the mechanism level (200 take/release pairs beside a spawning thread, inside the test), not as 200 reruns of every_build_of_a_run_gets_one_build_tag. affected --repeat cannot select a single xtask unit test, and the rules forbid shell loops.

## Next step
None. Land it.
