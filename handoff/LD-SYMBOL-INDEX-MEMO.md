# LD-SYMBOL-INDEX-MEMO: resolve each symbol index once per object relocation pass

Branch `task/ld-symbol-index-memo` from origin/next ced4ee145; role mei `~/w/s3` (Skylake-SP). Code head f6732f9a9;
the record and handoff commits sit on top of it.

## Done
* `crates/ld/src/reloc.rs`: `SymbolMemo` (pub), `MemoRoom`, `NoRoom`, `MemoSlot = [u64; 2]`, `MEMO_MIN = 1024`,
  private `Answers`. `pass1` and `relocate_deferred` open a pass (`SymbolMemo::begin`, inline threshold test: refs >=
  1024 or refs > symbols; `open` is cold). `pass1`'s entry loop is `pass1_entries::<A, I, MEMO>` (inline(always)): an
  object below the threshold runs the copy that never asks the memo. `Answers::quick`/`target` return the plain lookup
  when the pass has no slots; `put` finds its slot before building the tag. COPY and `canonical_slots` not memoised.
* `crates/boundary/src/ld/table.rs`: `MemoMap` (zero mapping on first ask, larger replaces, unmapped on drop); used in
  `link.rs` (start) and `dlopen.rs` (both passes of a set).
* Test `crates/ld/tests/reloc.rs::reloc_memo_duplicate_references_bind_as_each_lookup` (versions, weak, undefined weak,
  IFUNC resolver count, GD TLS; memo vs `NoRoom` identical; failing dlopen set runs no resolver).
* D-27.96 amended (paragraph "Amended (LD-SYMBOL-INDEX-MEMO, 2026-12-09)"; tests list has the new test).

## Measurements (perf stat instructions:u, median of 5, release products; before/after in one session)
mei: vim 21,097,147 -> 7,895,969 (ref 4,935,799); gdb 359.7M -> 342.7M (ref 302.3M); small rows within +-0.03%
(empty +57, true +21; most lower). Intel PT (exact): what remains is pass1's threshold test (+70) and ld.so's own
self-relocation (+12). History: the first version cost +0.6-0.9% on every small start (memo-off get/put per
relocation); fixed in 4244d04e2, 14a6e57f6, f6732f9a9. keke (Zen 1): see D-27.96 / report.
Scripts: mei `~/work/LD-SYMBOL-INDEX-MEMO/{counts.sh,counts2.sh,counts3.sh,counts5.sh,final.sh}`, keke
`~/work/LD-SYMBOL-INDEX-MEMO/{counts-keke.sh,final.sh}`; parser `~/w/.scratch/LD-SYMBOL-INDEX-MEMO/tab.py`.

## Jobs (final head f6732f9a9)
* mei `ld-symbol-index-memo-gate-4`: affected --run && xtask test && NIJI_FULL_PROFILE=1 so && hot_text_products.
* mei `ld-symbol-index-memo-plants-4`: 7 plants (`~/work/LD-SYMBOL-INDEX-MEMO/plants.txt`), incl. memo-loop-never-memo.
* mei `ld-symbol-index-memo-counts-final2`, keke `ld-symbol-index-memo-counts-keke-final2`.
* Superseded (older heads): gate (clippy red, fixed), gate-2 (no .changed after a plain rsync), gate-3 (stopped,
  affected had passed), plants (refused line), plants-2 (tree changed mid-run), plants-3 (6/6 caught, pre-split code).

## Not to redo
* The design survey and threshold data; the plan document (docs/plans/LOADER-SYMBOL-CACHE.md) is not edited.

## Open
* `MemoMap` (boundary) has no plant; exercised by real starts with a qualifying object (vim, gdb: outputs identical).
* Sync the role only with `~/src/liella-ops/tools/sync_role.sh --story LD-SYMBOL-INDEX-MEMO --base origin/next`
  (a plain rsync --delete drops `.changed`).

## Exact next step
None: gate-4 green (rc 0, every step), plants-4 7/7 caught, counts done on both hosts; handed back. If the train finds a red: fix on the branch, sync with sync_role.sh, rerun that job under a new label.
