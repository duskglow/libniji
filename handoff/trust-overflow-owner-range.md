# TRUST-OVERFLOW-OWNER-RANGE (threat-model review K1)

Branch: task/trust-overflow-owner-range-2, rebased onto origin/next (d4ac1cd9e, which has EXECSTACK-AND-ZONE-REPORT-6
and -7), as the coordinator named for leg 2. Head: the commit that adds this note. Jobs on shiki for this leg:
trust-overflow-owner-range-2-gate (green), -plants (plants file handoff/TRUST-OVERFLOW-OWNER-RANGE-2-plants.txt),
-percall (validation/percall/time_zone.c, next against this branch). Results are in the report json.

## Decisions in force
- There is one overflow-uid rule, in niji-trust. `Who::unmapped_owner: Option<Unmapped>`. Only
  `UidMapScan::finish` makes an `Unmapped`, and only when no range of `/proc/self/uid_map` covers the
  overflow uid. The scan fails closed: a malformed line, a line over 48 bytes, more than the kernel's 340 lines
  (user_namespaces(7)) or a failed read all count as mapped. `owner_ok` admits it only when the process is not secure.
- The reader (`core::time::unmapped_owner`) stops once `UidMapScan::settled()` (a range covers the ID), so a file
  that never ends (bind-mounted over uid_map) cannot keep it reading. `finish` judges text after the last newline
  only when there is some. The bound and the stop were added in this leg. They went into the rebased first commit
  while its conflict was resolved, and the test fix is in the bound commit.
- read_open keeps next's shape: the root-only verdict, then the cold `refused_zone_stands`. That function asks the
  real user, then (not secure only) the overflow owner. Each is asked only when the one before refused. read_open's
  source is unchanged apart from its doc comment, which states the narrowed rule (review blocking 2).
- time_load keeps both asserts: next's (a directory is not reported) and this branch's (the real user's file
  reads no /proc file, through Faulty). The namespace test is renamed
  `unmapped_owner_is_the_overflow_id_only_when_uid_map_leaves_it_unmapped`. D-X.281 keeps next's body.
  Only its part (2) is restated as the narrowed rule. Its tests list adds `uid_map_scan` and the new name.
- Threat model: X2 is next's text and X3 is the narrowed rule (review RV2 closed). M2 merges next's "file the
  kernel ran" sentence with the overflow rule (loader owner None at the overflow ID; a static program has none).
  A5 now says how RV2 is answered.
- Plants: overflow-read-before-real-user is rewritten against `refused_zone_stands`
  (`who(uid, None)`). Two new plants cover the line bound and `settled`. The two secure-TZDIR plants
  of leg 1 are dropped: that code is next's (-6) and was proven there.

## Open questions
- None blocking. Not done (review notes, non-blocking): nothing tests that a failed read in the middle of uid_map
  gives None (`break false`). No fake map is needed: a scan fed no bytes finishes as `Unmapped`, so
  `Faulty::fail("read", EIO, 1, 1)` (the overflowuid read passes, the first uid_map read fails) tells
  `break false` from `break true` in the initial namespace too. M2 (`Who::for_process`) is still doc only: whoever builds it must make the
  loader owner None at the overflow uid.

## Not to redo
- The rebase and conflict resolution. Clippy, static and the full precheck were green on the rebased tree.
  niji-trust tests passed, and time_load passed both outside and under `unshare -r -m`.

## Next step
- If a named job is red, fix it. Otherwise nothing is left.
