# PRECHECK-HEAD-PROSE handoff

Branch `task/precheck-head-prose`; code head 21ba5f6bb (the role shiki:~/w/sh4 holds it); this note is prose on top.

## Done
- xtask/src/precheck.rs: `PROSE_DIRS` is the one definition of the verifier's TESTED_EXCLUDES in xtask. `is_prose`
  (the role's mtime form) and `prose_pathspecs` (git's `:!handoff/ ... :!*.md`) both read it. `git_code_diff` does
  both the tested check (`git_tested_diff`) and the head check.
- `head_verdict` in a git checkout: if the hand-back head differs from HEAD only in prose, it is a NOTE
  ("... only in prose ...: not judged"). A code difference, a head git does not know, or uncommitted changes stay
  RED. The role path (no git) still says RED, and its line keeps the parseable form
  `the role holds <40-hex> (synced <t>), not <sha>`.
- Tests: `a_head_that_differs_only_in_prose_is_a_note_and_code_is_red`,
  `the_head_check_and_the_tested_check_share_one_prose_rule`. The first run failed on the dirty case (fixed in
  21ba5f6bb). The rerun was queued on a saturated shiki, so I cancelled it; the gate covers these tests.

## Premise gap (challenge #9856, accepted)
The head RED comes from the role path. The role has no git and nothing on shiki holds B, so xtask cannot judge
the pair there. The fix that uses the verifier's own function (`dispatcher.tested_diff`) belongs in liella-ops
handback.py: `handoff/PRECHECK-HEAD-PROSE-handback.patch`, against liella-ops main 16c892d. When every red line is
a role-holds-A head RED and every (A,B) pair passes tested_diff with no files, the red becomes a NOTE. If a WAIT
line is also present, it follows the existing PENDING JOBS path. A dirty sync, no synced head, any other red, or a
pair git cannot tell stays red. 3 new tests; tests/test_handback.py ran 67 tests, all OK, in a scratch clone. The
coordinator applies it under change control.

## Replay (`handoff/PRECHECK-HEAD-PROSE-replay.tsv`)
- 54 head-RED events since 12-01. 47 name a full pair, which makes 40 distinct (A,B) pairs.
- 40 of 40 pairs differ only in prose (git diff A B without TESTED_EXCLUDES is empty). Most touch 1-3 files in total.
- 2 of those events also had a dirty-sync red, which stays red. 11 pairs came with a wait or no-job part.
- 7 events are unpaired: 4 truncated, 2 with no synced head, and the challenge texts themselves.

## Open / next
- Gate `precheck-head-prose-gate` on shiki was queued at 18:21Z (the host was saturated): read its verdict.
- Plants were not run (the brief names only the gate). The new tests catch the planted mistakes this change guards
  against: an exact-match head (the prose case goes red) and a pathspec list that differs from is_prose.
