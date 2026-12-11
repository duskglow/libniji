# XTASK-STATIC-LIST-LINES-2

- Branch: task/xtask-static-list-lines-2 (continues task/xtask-static-list-lines, b5e3f2327).
- Done: merged origin/next (merge commit). The one conflict was `static_list()` in `xtask/src/main.rs`: next
  still had the one-line array (now `; 52`) and added `("memo-sites", memos::check)`. Resolved by keeping
  this branch's one-entry-per-line Vec and inserting `memo-sites` at its sorted place (between `measure-sites` and
  `mode-reads`). A set comparison of both sides showed that was the only entry difference (51 vs 52).
- Decisions in force: those in handoff/XTASK-STATIC-LIST-LINES.md (alphabetical run order; the form test
  `static_list_is_sorted_one_per_line`).
- Proof on the merged head: precheck GREEN; direct gate and plants (handoff/XTASK-STATIC-LIST-LINES-plants.txt),
  rerun because the conflict was in the code the plants target.
- Open: the CI merge helper rejected the last merge with "UNEXPECTED SHAPE: ... no usage line / checks array". It
  looks for the old one-line array. Once this lands, that auto-resolve step for the static list either needs
  updating or can go, because distinct insertions now merge on their own (an ops-tooling item, outside this repo).
- Next step: none for this story; the full fix is XTASK-CHECK-REGISTRY.
