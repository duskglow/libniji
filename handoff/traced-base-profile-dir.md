# TRACED-BASE-PROFILE-DIR handoff

- Branch: task/traced-base-profile-dir-2 (continues task/traced-base-profile-dir; from origin/next 935bc61ef).
  Code head 987ca1cf5: gate `traced-base-profile-dir-2-gate` and plants `traced-base-profile-dir-2-plants` green on mei.
- Change: `xtask/src/tracedset.rs` now treats `NIJI_TRACED_BASE` as the store root. The check reads
  `$NIJI_TRACED_BASE/<profile>/<merge base>/`, where `<profile>` is the `fast` or `release` profile being built.
  If the root itself holds `<merge base>/`, a profile's directory was exported in the root's place. The NOT CHECKED
  line then says so (`no_base_build`). It stays a pass, because the store is not delivered yet (owe #629).
- Decisions: D-X.280 (`amends = ["D-X.276"]`). D-X.276's body is unchanged from its 12-13 text (review R1 blocking 1).
  What the check compares is unchanged.
- Review R1 notes: all four were done: the check_in doc names the store root, the no-op remove_file is gone,
  handoff/traced-set-per-story.md line 15 names `<profile>/`, and there is a hint for the profile-directory export.
- Tests: `one_store_root_serves_both_profiles_each_from_its_own_directory` covers these cases:
  - an old-layout base (at the root) is NOT CHECKED for both profiles, with the hint;
  - each profile reads its own directory;
  - a missing profile directory is NOT CHECKED;
  - a mismatched id is still refused.
- Plants: `root-without-profile` and `no-profile-dir-hint` were both CAUGHT. See handoff/TRACED-BASE-PROFILE-DIR-2-plants.txt.
- For ops (TRACED-BASE-DELIVERY): story gates export the store root (`~/ci/traced-base`), not `~/ci/traced-base/fast`.
- Open questions: none.
- Next step: none (land).
