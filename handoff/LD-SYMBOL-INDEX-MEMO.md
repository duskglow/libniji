# LD-SYMBOL-INDEX-MEMO: resolve each symbol index once per object relocation pass

Branch `task/ld-symbol-index-memo` from origin/next ced4ee145; role mei `~/w/s3` (Skylake-SP). Code head 3ce1adf66
(pushed; the handoff commit sits on top of it).

## Done (head 3ce1adf66)
* `crates/ld/src/reloc.rs`: `SymbolMemo` (pub), `MemoRoom` trait, `NoRoom`, `MemoSlot = [u64; 2]`, `MEMO_MIN = 1024`,
  private `Answers` (one pass's view: `get`/`put`/`target`/`quick`). Pass 1 (`pass1`) and `relocate_deferred` each
  open a pass (`SymbolMemo::begin`, counting RELA minus `DT_RELACOUNT` plus JMPREL from the tables they already open);
  the quick path and `one`'s non-COPY `target` calls go through it. COPY and `canonical_slots` are not memoised.
  Slot tag = pass id (bits 0-31), definer+1 (32-62), IFUNC (63); wrap clears. `relocate`, `relocate_first`,
  `relocate_deferred`, `relocate_all` take `memo: &mut SymbolMemo<'_>`.
* `crates/boundary/src/ld/table.rs`: `MemoMap` (zero mapping on first ask, replaced by a larger one, unmapped on drop).
  Used in `link.rs` (start, one room for every object) and `dlopen.rs` (one room for both passes of the set).
* Test `crates/ld/tests/reloc.rs::reloc_memo_duplicate_references_bind_as_each_lookup` (passes on mei): libu/libu2
  with 160/82 R_X86_64_64 to vf@@V2, vf@V1, IFUNC, data, weak undefined, plus GD TLS; memo vs `NoRoom` give identical
  bytes and resolver log (48 calls), lookups counted via `UniqueRegistry::bound`; failing set runs no resolver. Other
  model tests pass a memo (`memo_room()`).

## Decisions in force
* Threshold rule (data: mei readelf, `~/work/LD-SYMBOL-INDEX-MEMO/dupcount.py`): memo when refs >= 1024 or refs >
  symbols. libpython R=16,018 N=2,280 D=724; p11-kit R=449 N=215; libstdc++ R=4,342 N=6,288 dup 1,709; C objects
  (ls 118, true 43, vim 360, gdb 874, glib 269, libcrypto 142, python3.12 526) zero dups and below both.
* Unique symbols ARE memoised (registry answer is fixed once recorded within a pass); `bound()` skipped on a hit
  (dlopen's `Uniq::bound` sets a bit: idempotent).
* D-27.96 is to be AMENDED (brief), not a new row (D-27.111 is taken by someone else).

## Jobs (mei)
* `ld-symbol-index-memo-gate`: affected --run && xtask test && NIJI_FULL_PROFILE=1 so && hot_text_products (§9).
* `ld-symbol-index-memo-plants`: `~/work/LD-SYMBOL-INDEX-MEMO/plants.txt` (6 plants), dir
  `/mnt/zram/claude/LD-SYMBOL-INDEX-MEMO/plants-1`.
* `ld-symbol-index-memo-counts`: `~/work/LD-SYMBOL-INDEX-MEMO/counts.sh` (BASE=ced4ee1457b51e4c57ab710701ed0400ee0a8964
  passed in the environment; if the log says "base sha", rerun with BASE set inside the script). Builds release
  products of base and head in `/mnt/zram/claude/LD-SYMBOL-INDEX-MEMO/counts-*`, then the plan's measure.py on
  `~/work/LD-SYMBOL-INDEX-MEMO/cases.tsv` (vim, gdb = libpython-embedding, py-cext, empty main, D-27.96's nine).

## Not to redo
* The design survey and the threshold data above; the plan document (docs/plans/LOADER-SYMBOL-CACHE.md) is not edited.

## Open
* Plants cover reloc.rs only; `MemoMap` (boundary) is exercised only by real starts with a qualifying object (vim,
  gdb in the counts job: output identical is its check). No plant there yet.
* The brief asks for the counts "on mei and on the instr host": the second host is not named anywhere I found;
  D-27.96 used the Zen 1 host (keke/shiki: check `lscpu`). Rerun counts.sh there (needs its own copy of the plan's
  measure.py) or say so in the hand-back.

## Exact next step
1. `~/bin/jobwait ld-symbol-index-memo-gate ld-symbol-index-memo-plants ld-symbol-index-memo-counts` on mei; fix reds.
2. Amend `records/decisions/D-27/D-27.96.toml` (body: an amendment paragraph with the counts; tests list: add the new
   test) and regenerate any generated view with its xtask command (check `plan/07-decisions/s26-29.md` header).
3. Report json `handoff/reports/LD-SYMBOL-INDEX-MEMO.json`, push, precheck, `ops handback-check`.
