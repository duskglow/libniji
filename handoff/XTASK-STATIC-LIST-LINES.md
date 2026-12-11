# XTASK-STATIC-LIST-LINES

- Branch: task/xtask-static-list-lines (from origin/next c2f4fa143).
- Change: `xtask/src/main.rs` `static_list()` returns a `Vec<(&str, StaticCheck)>`, one entry per line, sorted by
  name, no fixed length. Call sites unchanged (`static_checks`, precheck's `static` step and its test). Same 51
  checks; the run order is now alphabetical (each check is independent and all run even when one fails).
- Test: `static_list_is_sorted_one_per_line` (main.rs `mod tests`): names strictly increasing (catches a duplicate
  from a bad merge), and each entry alone on its own source line (read with `include_str!`).
- Plants: `handoff/XTASK-STATIC-LIST-LINES-plants.txt` (unsorted, duplicate, two-on-a-line).
- Adding a check now: insert one line at its sorted place. Two branches that add at different places merge
  cleanly; two adding next to each other can still conflict (they touch neighbouring lines). XTASK-CHECK-REGISTRY
  is the full fix.
- Next step: none for this story.
