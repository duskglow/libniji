# DIFFERENCES-DOC-FRAGMENTS: handoff (shift 1 -> 2)

Branch task/differences-doc-fragments; head: the WIP commit after this note. Role keke:~/w/n2. Decision id reserved:
D-X.194 (write records/decisions/D-X/D-X.194.toml; plan/07-decisions is train-owned).

## Decisions in force (shift 1)

* Model = spec/abi/PROVENANCE (D-X.172), not the release notes: the document is a TRAIN-OWNED view rendered by
  `cargo xtask records-gen` (records/views.toml now has view `differences`, kind `differences`, dir
  docs/differences.d, head docs/differences.d/layout.md). Why: a branch that regenerates a shared generated file
  still conflicts with a concurrent one (both append to the same table); train-owned means branches never touch
  docs/differences-from-glibc.md, the train runs records-gen --in-place after composing (TRAIN_GENERATORS), and the
  `path =` line makes CI (ops/ci.py train_owned_files, VIEW_PATH_RE) and precheck hold a branch that hand-edits it.
  Out-of-date check = static `records-gen` (advisory on a branch, fatal under NIJI_TRAIN=1) + `records-gen --check`.
* Fragment: docs/differences.d/<table>/<slug>.md = `---` / `order: <n>` / `---` / one `<key>: <cell>` per column
  (keys from the layout's marker `@rows <table>: <keys>`); rows sorted by (order, path). layout.md = every non-row
  line + markers. A bare `|` in a cell is rejected (write `\|`).
* Migration: scratch script ~/w/.scratch/DIFFERENCES-DOC-FRAGMENTS/split.py (copy it to
  handoff/differences-doc-fragments/split.py for the record). Output already in the tree: 403 rows, 13 tables
  (behaviour 326 incl. 6 moved, cleanup 6, user-facing 18, utilities 14, iconv 6, libm-* 33, libmvec 1).
  Two repairs, explained: (1) 3 rows (old lines 84, 217, 263) had a bare `|` inside a code span (GitHub splits the
  cell): written `\|`; (2) 6 rows of "Candidates for cleanup" (old lines 599, 601-605) had the Behaviour table's five
  columns in a four-column table (the fifth cell, Clauses, was dropped when rendered): moved to the end of Behaviour.
  Plus the one @generated first line. Everything else must be byte-identical: VERIFY (step 1 below).
* Measured: of 105 non-merge commits since 11-09 touching the doc, 100 changed only table rows, 5 also prose; so prose
  stays in layout.md (no per-paragraph fragments).
* In-flight risk: a branch whose merge base predates the landing and hand-edits the doc is NOT held (CI reads
  views.toml at the merge base) and the train's regeneration drops its row. Today only 3 stale October branches
  touch the doc (time-spec-gaps-settle{,-2}, strto-internal-group-4). Claim posted: team #20.

## Code written (uncompiled!)

xtask/src/differences.rs (parse_layout, parse_fragment, load_from, render_from, rows, generated(); 4 unit tests),
main.rs `mod differences;`, records/mod.rs ViewKind::Differences + "differences" kind, records/render.rs renders it
first, trace.rs reads rows from fragments (problems name the fragment path), precheck.rs DOCS_ID_DIR + test
unassigned_id_in_a_differences_fragment_is_red.

## Next steps

1. On the role: sync, `cargo xtask records-gen --in-place`, then `git diff docs/differences-from-glibc.md` must show
   only: line 1 added, 3 rows with `\|`, 6 rows moved from the end of cleanup to the end of behaviour. Then
   `cargo xtask records check`, `cargo xtask trace`, `cargo test -p xtask differences records precheck trace`, clippy.
   check.rs `views_sane` may need nothing; confirm `records check` accepts the new view.
2. Records tests: add one in records/mod.rs tests (or differences.rs) proving via `stale()`/`gen_cmd(check)`: a hand edit
   of the view is stale, and a fragment added without regeneration is stale (the brief's plants target these).
3. Write docs/differences.d/README.md (format, `order` = highest in the table + 10, slug names, preview under
   target/records-views/, never edit the document); README must be in NOT_TABLES (it is).
4. Point docs at fragments: CLAUDE.md rule 2, CONTRIBUTING.md, docs/PRINCIPLES.md §2, docs/compat-flags head
   (records/views/compat-flags.head.md), oldname.rs generated_view() (add docs/differences-from-glibc.md).
   Check xtask/src/affected.rs docs_only test still fine; `cargo xtask affected --list` (new top-level xtask file).
5. D-X.194 record, release note docs/release-notes.d/DIFFERENCES-DOC-FRAGMENTS.md (section contributors).
6. Plants file (docs/plants.d or own file per docs/plants.md): stale() without the differences view; render dropping
   a row / ignoring order; parse_fragment accepting a bare pipe; trace not reading fragments; precheck DOCS_ID_DIR.
7. Merge demo: two scratch branches off this head each add a fragment to behaviour/ with the same order; `git merge`
   both into a third: no conflict; records-gen renders both. Record the commands/output in this note.
8. Gate (jobrun, label differences-doc-fragments-gate1), plants, precheck, handback-check. Hand-back must name for
   liella-ops: rules/developer-flow.md line 60 + reference §13 ("differences row" -> a fragment in docs/differences.d/),
   ops/ci.py REGEN_TABLE row for docs/differences-from-glibc.md (records-gen fallback), and train_owned_files reading
   next's views.toml as well as the merge base's (holds in-flight branches that hand-edit a new view).
