# HEAP-GROWTH-IN-PLACE (2026-12-09)

Branch `task/heap-growth-in-place`, code head 5b6c64396 (later commits: records, handoff only). Role keke:~/w/n2
(Zen 1). Files changed: `crates/rt/src/heap.rs`, `crates/rt/tests/heap_and_sync.rs` (LS-HEAP-FOOTPRINT: same file).

## Findings
* Premise mechanism was false (challenge #9494, accepted 02:20Z). Static `du -s tree` makes ONE realloc (4352 B);
  14282 mallocs of 264-312 B (fts entries), 14290 frees, peak about 3032 live blocks. Every memmove (27138 calls,
  2-32 B) is fts_alloc copying a name into a fresh small block: "memmove first touch" = small-block fill.
* Bisect: af62ba45a (heap-walk-address-space, D-3.26) vs its first parent 3c1b0b64b: du static faults 3522 -> 3772
  per 10 runs; tar-c 439 both (job heap-growth-in-place-bis-af62). Endpoints from cached kits, `du -s tree`,
  setarch -R: de86ab08b 340, 623550dac 365 per run.
* Pagemap at exit (gdb, scratch pm.py): de86ab08b class 320 = 4 slabs x 64 pages; 623550dac class 288 = 4 x 64
  pages plus class 320 25 pages. Cause: the current slab was filled to its end before freed, already written blocks
  of the class's other slabs were reused.

## Change (D-3.31)
Per-slab touched frontier (record word 7 `R_FRONT`); `K_END` stops the search there; `refill` opens the next word,
or (cold `reuse_partial`, only when a partial slab exists) switches to the partial slab when >= 64 of its opened
blocks are free. `alloc_small` and the fast paths are byte-for-byte unchanged. Class table untouched (issue-21 bound
kept).

## Numbers (static kit, keke, 10 runs per row; base b2af8d87f)
| row | base | new | glibc | ratio |
|---|---|---|---|---|
| du faults | 3772 | 3632 | 3332 | 1.132 -> 1.090 |
| tar-c faults | 436 | 436 | 401 | 1.087 |
| ls-l-enUS faults | 3522 | 3532 | 3112 | 1.132 -> 1.135 |
| sed-s faults | 235 | 236 | 212 | 1.108 -> 1.113 |
Instructions within +-0.1% (du -0.27%). Start-up (`ls --version` 67, `sed --version` 71) unchanged. The ls/sed +1
fault per run: `ls -l tree` touches the same 27 anonymous pages and the same 103 distinct pages on both kits; text
pages shift by one (0x552 -> 0x553): a layout shift, not placement. Open: ruling on that +1.

## Not to redo
The first form (cold `advance` called from `alloc_small`) measured the same; the restructure did not move the +1.
The gdb Python FinishBreakpoint malloc trace is too slow on keke under load (killed); pagemap-at-exit is the tool.
wl_alloctrace.sh ran the dynamic kit (WL_LINK not passed through) and hooked 1 call: tooling gap.

## Next step
Hand-back check red (step precheck) on 74e2d1e90: gate, plants, counts2 and startup tested code tree f0d27065e (= 5b6c64396); later commits are records/handoff only; the startup job (cargo xtask test + full-profile hot_text_products, both green) was started as kind gate, so precheck wants an affected verdict in it. Rerun on the final head: affected --run as the gate, and the start-up pair as kind test. Static/clippy timed out in handback-check (dispatcher runs them).
Ruling on the ls-l-enUS/sed-s +1 fault; ls-l-enUS's own heap gap stays LS-HEAP-FOOTPRINT's.
