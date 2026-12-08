# CDIFF-RERUN-ON-SIGNAL handoff

## State
* Branch `task/cdiff-rerun-on-signal` from origin/next 1a87f7fb5. Tool code only (`handoff/configure-diff/`,
  `tools/snapshot/steps.toml` step `cdiff` keep list, `xtask/tests/snapshot_validate.rs`); no libniji code.
* `signals.py`: after the first diff, lists the differing packages that have a config.log check whose conftest ended
  with exit status >= 128 on a side while that check's result differs between the sides (`signals.tsv`).
* `after.sh` (split out of `cdiff.sh`): extract, diff, one rerun of the listed packages on every side in
  `<run>/rerun` (never a second), `diff.py --rerun` (a row of a rerun package stays only if the rerun still has
  that probe differing; `rerun.tsv`; summary line `cdiff: RESULT rerun=P rerun-kept=K rerun-dropped=D`), then
  `differing.tar` with every differing package's `out/*.tar` (and its rerun's).
* `cdiff.sh` honours `CDIFF_TMPDIR` (what the kit's `cdiff-z.sh` copy added), so the kit copy can become `cdiff.sh`.

## Decisions in force (local, tool-only)
* The rerun is triggered per package, not per row: config.log does not name the cache variable a check sets, so a
  signalled check is tied to the difference by its differing result line. A check killed the same way with the same
  result on every side never triggers it.
* A rerun row keeps the rerun's values; a rerun without probes keeps the first run's rows (`kept rerun-nodata`).
* The rerun summary line is not a compared result line (the step's `results` stays `^TWO-SIDE`).

## Proof
* `test_rerun.py` (5 tests; gate: `xtask/tests/snapshot_validate.rs`): fixtures generated from the real run's inetutils
  config.logs (getcwd long-file-name check; fflush-on-input-streams as the real difference).
* Real run mei `cdiff-rerun-on-signal-real1`: 6 packages (inetutils, libsigsegv, libunistring, p11-kit, sed,
  texinfo), 2026-12-03.2 debs: rerun=0, diff.tsv byte-equal to the previous diff.py's on the same probes;
  `after.sh` (final code) on the same run dir gave the same diff.tsv; differing.tar 24 tars (0.15 to 0.97 MB each).
* Gate `cdiff-rerun-on-signal-gate2` (rc 0), plants `cdiff-rerun-on-signal-plants3` (5 of 5 CAUGHT; earlier: gate1, plants2 before the test moved into snapshot_validate.rs; plants1 refused for a malformed line), file
  `handoff/CDIFF-RERUN-ON-SIGNAL-plants.txt`).

## Open questions
* Deployment: the snapshot kit runs `cdtool/configure-diff/cdiff-z.sh` (a Nov 29 copy). The next snapshot story must
  copy `handoff/configure-diff/` into its kit's `cdtool/configure-diff/` (and use `cdiff.sh`, or copy it over
  `cdiff-z.sh`); until then the step runs the old tool and fetches no `rerun.tsv`/`signals.tsv`/`differing.tar`
  (validate.py logs a keep fetch failure, which does not fail the step).
* differing.tar size per snapshot: about 21 differing packages x 4 tars at 0.15 to 1 MB: tens of MB in the state dir.

## Not to redo
* No autoconf or gcc on the agent host; fixtures come from the real run (mei `~/work/CDIFF-RERUN-ON-SIGNAL/cut.txt`).

## Exact next step
Snapshot story: refresh the kit's cdtool from `handoff/configure-diff/` as above.
