# PRECHECK-TRAIN-OWNED-NOTE (runs 1 and 2)

Branch `task/precheck-train-owned-note-2` (stacks on `task/precheck-train-owned-note`). Code head af46fb9b2; report
`handoff/reports/PRECHECK-TRAIN-OWNED-NOTE-2.json`.

## Done
- `xtask/src/precheck.rs` `train_owned_verdict`: a changed train-owned view is a NOTE, not red. The note gives the
  file, the exact `git checkout <merge-base> -- <file>` command and "to change it, edit ..." (run 1).
- Run 2 (review CR-PRECHECK-TRAIN-OWNED-NOTE-R1, blocking 1): `train_owned_source(views: Option<&[View]>, f)` takes
  the typed views from `records::load_views` and uses `Kind::name()/dir()` and `ViewKind`. The second hand-written
  views.toml parser and the kind-to-directory map are gone. If views.toml does not load, the note uses the generic text.
- Review notes handled:
  - views.toml is loaded only when a train-owned file changed.
  - `.synced` is read once on the role path (`synced_merge_base`, `base_src_of`).
  - The index view hint: edit the `## <n>. <title>` heading in each section view's head file.
  - A table view's hint names `ops reserve --story <story> <series>` before `cargo xtask records new <kind> <id>`.
  - "to change it, edit" now comes before the list.
  - The module doc says CI's own rule stays red.
- Test `train_owned_view_change_is_a_note_with_the_restore_command`:
  - It reads the repo's real `records/views.toml`.
  - It covers the decision (two series, head and tail), compat, differences and index views, KERNELS.md, a restored
    view, no view changed, an unknown merge base and a views.toml that does not load.
  - It also checks the merge base as `Changes::find` gets it, from git (a scratch repo) and from a role's `.synced`.
- Plants: `handoff/PRECHECK-TRAIN-OWNED-NOTE-2-plants.txt` (7).

## Decisions in force
- `train_owned_files` keeps its lenient `path = "..."` line scan. It mirrors CI's `train_owned_files`, so precheck
  names the same files CI does, even for a views.toml that `load_views` rejects. Only the hint uses the typed views.
- `xtask/src/affected.rs` `XTASK_TOOL_USES` has a row (precheck, records). The first gate run (`-gate`) failed on
  `tool_modules_stay_off_the_product_path` because precheck now names `records`. No full-gate step calls it, and its
  test is an xtask unit test, which a records change selects. So `records` stays in `XTASK_TOOLS`, and the table doc
  now says a precheck-only use qualifies as well as a static-only one.

## Open
- Landing order: the note says the dispatcher restores the view. That holds only once ops TRAIN-OWNED-AUTOFIX
  (branches `task/train-owned-autofix`, `-2`) lands. Until then ops `handback.py` step b still reports the file.
  The note's restore command fixes it either way. Recommend landing this after the ops change.

## Next step
None. Gate precheck-train-owned-note-2-gate2 (841 passed) and plants precheck-train-owned-note-2-plants2 (7/7 caught) are green on af46fb9b2.
