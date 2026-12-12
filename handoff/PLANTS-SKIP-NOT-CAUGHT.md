# PLANTS-SKIP-NOT-CAUGHT: a skip is not a catch

Branch `task/plants-skip-not-caught`, code head 32b260ca3 (later commits: handoff only). Jobs on shiki role sh4:
`plants-skip-not-caught-gate` (`~/bin/gate 16G cargo xtask affected --run`), `plants-skip-not-caught-plants`
(`handoff/PLANTS-SKIP-NOT-CAUGHT-plants.txt`, dir `/mnt/zram/claude/PLANTS-SKIP-NOT-CAUGHT/plants-1`). Logs on shiki:
`~/pssc/gate.log`, `~/pssc/plants.log`.

## What changed
- `xtask/src/plants/skips.rs` (new): reads `SKIPPED <set>: <reason>` lines from a plant's log (the line
  `skip_note::skipped` prints, the shape `affected` counts). A plant with skip lines is caught only by a failure of
  something that ran (the catcher names a test, a panic, a binary or the build) or by its limit. A pass, or a failure
  the log names nothing for (`no test the log names`), is SURVIVED with the skipped sets named, or WARN-SKIP when
  the plant's new `skips:<set>[,<set>]` field lists every one. EQUIVALENT, CAUGHT (timeout) and BUILD-TIMEOUT are
  unchanged. Every skip line is printed per plant and kept in `results.txt`. The summary gains `N WARN-SKIP`, and
  WARN-SKIP joins the hand-back WARN list.
- `parse.rs`: the optional trailing fields `skips:` and `layout:traced`, in either order.
- `copies.rs` + `plants.rs`: the copy carries the tree's `target/test-locales*` (rsync -a --delete, without `*.lock`
  and `*.tmp-*`) before the baselines. Why only these: of the 81 distinct skip reasons in `crates/` (scratch survey),
  all are host tools, CPU features or privileges, which are the same in a copy as in its tree. The exceptions are the
  products (plants builds them) and the locales tests compile with localedef into `target/test-locales` (36 "no
  localedef" sites).
- `crates/core/tests/support/oracle.rs` `locale()`: a destination that exists without its probe file is removed
  under the lock before the rename. Before this, the rename failed (ENOTEMPTY) and the caller reported "no localedef"
  even though localedef was present. That is the likely mechanism of #10821/#10891: a plants copy reset removes a
  target file "rewritten in place", which leaves a partial locale directory. NOT PROVEN: nothing reproduced it.

## Verdict impact on existing plants files
None of them can get a worse verdict except a plant whose command printed skip lines and either passed or failed
with nothing named. A pass was already SURVIVED; it now also names the skipped sets. An unattributed failure plus a
skip turns from CAUGHT/WARN-RC-ONLY into SURVIVED, and that is the case this story targets. None of the existing
plants files was replayed: the old logs are gone and no file records skip lines.

## Not done / open
- No `D-X.<n>` decision row yet: it needs `ops reserve` for a number. Proposed one-liner: "plants: a skip is not a
  catch; skip lines + unattributed failure or pass => SURVIVED / WARN-SKIP (`skips:`); the copy carries
  target/test-locales*".
- The oracle.rs fix has no plant: it needs a host localedef test of a partial cache entry.
- Seven other tests spawn `localedef` themselves (strto_internal_group, s07_locale_symbols, reload,
  s23_time_symbols, hot_text_products, locale/tests/reference, core/src/locale/mod.rs tests, time/format.rs tests)
  and may share the partial-entry rename flaw. Systemic follow-up: route them through `oracle::locale`.

## Next step
Read the job results; copy `results.txt` to `handoff/PLANTS-SKIP-NOT-CAUGHT-plants.txt`.
