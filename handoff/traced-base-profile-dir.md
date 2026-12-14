# TRACED-BASE-PROFILE-DIR handoff

- Branch: task/traced-base-profile-dir (from origin/next 935bc61ef); code head ef4bcfca1 (gate2, plants2 green on keke).
- Change: `xtask/src/tracedset.rs` now treats `NIJI_TRACED_BASE` as the store root. The check reads
  `$NIJI_TRACED_BASE/<profile>/<merge base>/`, where `<profile>` is the `fast` or `release` profile being built.
  The fix is one line (`base.map(|b| b.join(profile))`, where the base option is unwrapped) plus doc comments.
- Decisions: D-X.280 (new, reserved through ops); D-X.276's base path sentence now points to it. What the check
  compares is unchanged. The decision views are train-owned, so records-gen leaves the tree as it is.
- Tests: `one_store_root_serves_both_profiles_each_from_its_own_directory` covers four cases:
  - a root-level (old layout) base is NOT CHECKED for both profiles;
  - fast and release each read their own directory (fast passes, release reds on its own new key);
  - a missing profile directory is NOT CHECKED;
  - a mismatched id inside a profile's directory is still refused.
  The existing check test now writes its base under `fast/`.
- Plant `root-without-profile` (drops the profile join) is in the scratch plants file, which is also on keke at
  `~/work/TRACED-BASE-PROFILE-DIR/plants.txt`.
- For ops (TRACED-BASE-DELIVERY): story gates can export the store root (e.g. `~/ci/traced-base`) instead of the
  fast-only `~/ci/traced-base/fast`. The store layout (`<root>/fast/<commit>/`, `<root>/release/<commit>/`) is
  what handoff/traced-set-per-story.md step 3 already describes, so delivery's copy step needs no change.
- Open questions: none.
- Next step: none once the gate and plants are green; otherwise fix what they name.
