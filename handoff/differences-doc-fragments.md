# DIFFERENCES-DOC-FRAGMENTS: handoff (shift 2)

Branch task/differences-doc-fragments; role keke:~/w/n2. Decision D-X.194 (records/decisions/D-X/D-X.194.toml).
Claim: team #20.

## Decisions in force

* Model = spec/abi/PROVENANCE (D-X.172), not the release notes: the document is a TRAIN-OWNED view rendered by
  `cargo xtask records-gen` (records/views.toml view `differences`, kind `differences`, dir docs/differences.d, head
  docs/differences.d/layout.md). Why: a branch that regenerates a shared generated file still conflicts with a
  concurrent one (both append to the same table). The branch therefore does NOT commit the regenerated document (it
  stays as at the merge base; precheck reads views.toml at the head and would call an edit train-owned red); the train
  runs records-gen --in-place after composing. Out-of-date check = static `records-gen` (advisory on a branch, fatal
  under NIJI_TRAIN=1) + `records-gen --check`.
* Fragment: docs/differences.d/<table>/<slug>.md = `---` / `order: <n>` / `---` / one `<key>: <cell>` per column
  (keys from the layout marker `@rows <table>: <keys>`); rows sorted by (order, path). A bare `|` is rejected.
  Format and workflow: docs/differences.d/README.md.
* oldname.rs generated_view(): NOT extended (the document is rendered from fragments, which old-name checks itself;
  only views quoting records/ need the exemption).

## Proof so far

* Byte-identical regeneration (role, `records-gen --in-place`, then diff against the committed document): the only
  differences are line 1 (@generated), 3 rows with `\|` (old lines 84, 217, 263; each equal to the old row once
  unescaped) and the 6 five-column rows of "Candidates for cleanup" (old lines 599, 601-605) moved, byte-identical, to
  the end of the Behaviour table. Script: handoff/differences-doc-fragments/split.py.
* Unit tests (cargo test -p xtask --bin xtask: differences, records::, precheck::, trace::): 50 ok. records check ok,
  trace ok (403 rows from fragments), clippy rc 0.
* Merge demo (scratch clone, commands in the hand-back): off 57525d184, branches frag-a and frag-b each add
  docs/differences.d/behaviour/demo-{a,b}.md with the SAME order 3270; `git merge frag-b` into frag-a: rc 0, no
  conflict; records-gen on the merged tree renders both rows at lines 344-345, after the last Behaviour row. Contrast:
  the same two rows appended to the Behaviour table of the document at the merge base 4ad1448ab: CONFLICT (content) in
  docs/differences-from-glibc.md.

## Jobs (keke)

* SUPERSEDED: differences-doc-fragments-gate1 (rc 1 at 57525d184: affected::tests::docs_paths_select_static_only,
  caused by the literal docs/benchmarks.md in my precheck test; fixed in 7633ca5b1), differences-doc-fragments-plants1
  (11/11 CAUGHT, older head 57525d184).
* FINAL head 7633ca5b1: differences-doc-fragments-gate2 and differences-doc-fragments-plants2 (plants file
  keke:~/work/differences-doc-fragments/plants.txt) started ~05:50Z. Gate: "FULL: the train's" (xtask/src/*.rs: the
  xtask commands are part of the gate).

## For liella-ops (the coordinator's; name in the hand-back)

* rules/developer-flow.md (the "Differences" rule, §13 in developer-flow-reference.md): "a differences row" -> "a
  fragment in docs/differences.d/<table>/ (docs/differences.d/README.md); never edit docs/differences-from-glibc.md".
* ops/ci.py REGEN_TABLE row for docs/differences-from-glibc.md, if there is one: the fix is records-gen.
* ops/ci.py train_owned_files: read next's views.toml too (not only the merge base's), so a branch older than this
  landing that hand-edits the document is held instead of having its row dropped by the train's regeneration.

## Next step

1. `ssh keke '~/bin/jobwait differences-doc-fragments-gate2 differences-doc-fragments-plants2'` (rc 3 = call again).
2. scp keke:/dev/shm/claude/DIFFERENCES-DOC-FRAGMENTS/plants-2/results.txt to handoff/DIFFERENCES-DOC-FRAGMENTS-plants.txt;
   check handoff/reports/DIFFERENCES-DOC-FRAGMENTS.json (head = the commit gated); commit, push, sync (prose/handoff
   only after the jobs, so they stay valid).
3. On the role: `cargo xtask precheck --jobs differences-doc-fragments-gate2,differences-doc-fragments-plants2 --head <sha>`.
4. `ops handback-check DIFFERENCES-DOC-FRAGMENTS --head <sha> --jobs "keke:differences-doc-fragments-gate2, keke:differences-doc-fragments-plants2"`.
5. Team post: note re #20 (how to write a fragment once landed). Hand back COMPLETE with the liella-ops list above and
   the merge demo (fragments rc 0; old way CONFLICT).
