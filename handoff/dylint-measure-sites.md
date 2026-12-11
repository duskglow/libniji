# DYLINT-MEASURE-SITES handoff (leg 2: DYLINT-MEASURE-SITES-2)

Branch `task/dylint-measure-sites-2` (= `task/dylint-measure-sites` + this note and the report); code head c7c34014c
(merge base 3a05e4b2b). Status: INCOMPLETE by design: nothing that needs the tool lands until the owner rules (#11319).

## Decisions in force
- D-X.247 (records/decisions/D-X/D-X.247.toml), reserved for this chain, not defined on next. The D-X.231/235/240/241
  collisions of the last hand-back came from the generated decision table; c7c34014c left it at the merge base's view
  (`git diff 3a05e4b2b HEAD -- plan/07-decisions` is empty). Nothing to renumber.

## Step 0 (mei:~/w/s3, head c7c34014c)
clippy clean. static red only at measure-sites: "cargo-dylint 6.5.0 is needed (found: none); install it: ..." (mei has
no cargo-dylint; the designed message). Every other static check green.

## Row-for-row proof (keke, jobs dylint-measure-sites-2-rfr1 + -rfr1-cmp; RAM trees from keke's source mirrors)
Method: each tool lists every site it finds when measure-sites runs with an emptied measure-sites.tsv (every site is
then "no reason line"); the lint also ran directly per configuration (`cargo dylint --path ... -p niji-boundary`).
The branch files on keke were sha256-checked against c7c34014c. Scripts: keke ~/work/DYLINT-MEASURE-SITES-2/.
- Real checks, TSV as committed: base text 443 (1.0 s), branch lint 458 (cold 206 s), next text 443 (0.9 s): all green.
- xtask's lint view = the direct union over the 6 configurations: 458 = 458, no row differs.
- A, merge-base boundary: text 443 vs lint 458. 428 rows equal on file, function, reader AND line. The 15 text rows
  with function `?` (s16_nameservices.rs macro bodies: 13 strz, 2 strz_opt) are exactly 30 lint rows: each `?` row
  is 2 generated functions at its written-at line (`res_query`/`__res_query`, ... `dn_comp`/`__dn_comp`). Unexplained: 0.
- B, current next (78e90c659), the branch's lint unchanged: text 443 vs lint 456. Same 15 -> 30, plus 2 text-only
  rows: `wcsstr` and `wcswcs` (s04_strings.rs) read the needle with `ZText::whole` (17989f56e, after the merge base),
  a reader the branch's lint does not know. Nothing else differs.
- Per configuration: default 453; `runtime` adds 4 (publish, exec_stacks_at_start, start x2), `libm` adds 1
  (env_value_text); libresolv, ld, localedef add none today. Direct runs: first configuration 108-110 s (lint library
  and dependencies), each further one 18-23 s.

## What landing needs (owner ruling #11319 open)
- Hosts that run `cargo xtask static`: CI train (ci_host mei; ci_host:B kanon, lent), gate roles on keke (9, has the
  tools), mei (4), shiki (3), kanon (2, lent). Install on mei and shiki; kanon when it returns.
- Per host: cargo-dylint 6.5.0 + dylint-link 6.5.0 (`cargo install --locked ...`, crates.io; 13.5 MB of binaries;
  keke's install log: release builds 3m16s and 4m06s, docs/toolchain.md says about 270 s); nightly-2026-10-01 with
  rustc-dev and llvm-tools (1.5 GB on disk, 0.97 GB of it rustc-dev; rustup fetches it on the first run; download
  time not measured); ~/.dylint_drivers 6.3 MB. Per role: target/site-lint 245 MB. mei 76 GB free, shiki 280 GB.
- Cost: the train always runs the lint (NIJI_TRAIN): about 100 s warm, 206 s cold per train vs 1 s, against the open
  gate-time trend alerts. Precheck after a boundary change: about 100 s; unchanged boundary: 0.85 s (stored).
- Code: merge next into the branch (waste.rs conflicts with next's `("whole", "wcsz")` READERS line), add
  `ZText::whole` (inherent method of `strz::ZText`, kind `wcsz` as next's TSV rows) to the lint with a fixture use
  and a plant, rerun this proof on the merged tree (expect B's 2 rows to match), gate and plants on a role with the tools.
- Rollback: `cargo uninstall cargo-dylint dylint-link`, `rustup toolchain uninstall nightly-2026-10-01`,
  `rm -rf ~/.dylint_drivers` and each role's target/site-lint; revert the merge on next (the text scanner and the
  443-row TSV come back).

## Open questions
- RULING #11319 (install on mei/shiki/kanon and accept the train cost) is the owner's; nothing is installed elsewhere.
- Whether to keep libresolv/ld/localedef runs (no site today; ~60 s) or run configurations in parallel build dirs.

## Do not redo
The proof above; the D-X renumbering (nothing collides); the step-0 checks.

## Exact next step
After the owner's yes on #11319: the code step under "What landing needs", on a role with the tools.
