# PRECHECK-JOBLABEL handoff

Branch `task/precheck-joblabel` (code commit d7c123239 on f35e9de9c, next). Role keke:~/w/n1.

## What changed
- `xtask/src/precheck.rs` jobs step: each `--jobs` label (after a `host:` prefix for this host) is looked up first as
  jobrun stores it in this role (`JobLabel::stored`: the `~/bin/joblabel --story` rule, story from `--story` or the
  role's `.synced`), then exactly as typed (a job run outside a role keeps its typed label). The first candidate with a
  `jobs.tsv` row or a log is judged, under its stored name. None: red as before, naming the stored label
  ("no job (no log, no jobs.tsv row in ...)"; the hint now says labels carry joblabel's story prefix).
- Nothing else about what counts as red changed.

## Decisions in force
- The rule is carried in Rust, not by calling the helper (precheck also runs where ~/bin/joblabel is absent; no
  process per label). `the_stored_label_is_joblabels_rule` pins it to fixed cases and, where `~/bin/joblabel` is
  installed, to the helper's output (prints `SKIPPED joblabel-pin` otherwise). If joblabel's rule changes, that test
  goes red on the hosts.
- `joblabel --resolve` (the `.renamed` records) is not used: precheck knows the story, so the --story rule decides.
- Tests are in the module's tests (they need the private `jobs_verdict` fixture `jobs_case`); xtask is a binary
  crate, so the brief's `xtask/tests/precheck_jobs.rs` was not created.

## Evidence
- Gate `pj-gate` (stored as precheck-joblabel-pj-gate) on keke: rc 0, `affected: ok`.
- Plants `pj-plants`: 1 plant (literal lookup again), CAUGHT by
  `a_short_label_finds_the_job_jobrun_stored_under_the_story_prefix`; results in handoff/PRECHECK-JOBLABEL-plants.txt.

## Next step
None: review and land.
