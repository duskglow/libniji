# SLICE-CONTRACT-CARRY (backlog #271)

Branch `task/slice-contract-carry`, based on origin/next 611a2680a.

## What changed
- `xtask/src/precheck.rs`: `slice-contract` reads `plan/headers-generator-rulings.tsv` (tab-separated `chain`,
  `file`, `ruling`). For an `SL-HEADERS-*` story, a shared-generator file named by a row of its chain is a NOTE
  (the verdict is then `note`, not red). The row's chain is the chain's first story id; it matches that id and
  `<chain>-<n>` (digits only), case-insensitive. Any other generator file stays `RULING NEEDED` red.
- A row added by the branch itself does not count (lines in `Changes.added` for that file). A row with an empty
  ruling reference, or one containing NEW, TBD or ?, does not count either.
- In a role without merge-base source, every line of a changed file counts as added, so rows the branch touched
  are ignored there (stricter, never laxer).
- `plan/headers.md` 4.1 documents the carry. The rulings file has no rows yet.

## Not moot
SL-HEADERS-UNSHIPPED-REST-4 (and its branch) still exist, so the header series has continuations.

## Open
- Whoever accepts a ruling (owner or coordinator) adds the row on next, e.g.
  `SL-HEADERS-UNSHIPPED-REST<TAB>xtask/src/headers.rs<TAB>owner <date> (#8492)`. This run did not add the
  UNSHIPPED-REST row, because it did not see the accepted ruling's exact file list.
- No decision row was reserved: the change is a local tooling detail, recorded in plan/headers.md 4.1.

## Proof
Unit tests `slice_contract_names_a_slice_change_to_the_shared_generator` (extended) and
`slice_contract_carries_an_accepted_ruling_to_the_chains_continuations` (new). Six plants are in the hand-back.
