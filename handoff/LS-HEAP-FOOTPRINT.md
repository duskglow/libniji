# LS-HEAP-FOOTPRINT: where `ls -lR tree`'s extra heap pages came from, and the largest part cut

Branch `task/ls-heap-footprint`. Premise: docs/plans/WL-KITS-RED-CAUSES.md proposal 5 (G2): the static ls-l-enUS
row (1.139x glibc on the Zen 1 host) touches about 42 more heap pages per run.

## Per-class pages, before and after (one `LC_ALL=en_US.UTF-8 ls -lR tree`, static kit, mei's tree, setarch -R)

Method: gdb stops the run at `exit_group`, reads the heap segment's slab heads (class of each slab) and counts the
resident pages per slab through /proc/PID/pagemap; perf `-d` page-fault addresses with DWARF call chains name the
first touch. glibc has no classes: its heap total is given.

| region | glibc | libniji before | libniji after |
|---|---|---|---|
| classes 16..1536 (14 slabs) | - | 32 | 32 |
| classes 3072..14336 (6 slabs) | - | 9 | 9 |
| class 24576 (ls's first file table, 20800 B) | - | 6 | 6 |
| class 32768 (`sort_files` vectors) | - | 7 | 7 |
| class 40960 (dir stream, 32 KiB + header, grown as read) | - | 9 | 9 |
| class 65536 (ls's file table, realloc 31200 -> 64 KiB forecast) | - | **16** | **0** |
| segment metadata (heads + local bitmaps) | - | 14 | 13 |
| file table's large mapping (moved by mremap) | 107 at exit | 107 | 107 |
| small-block heap ([heap] / segment) | 61 | 98 | 81 |
| faults per run (perf stat) | 253 | 288 | 271 |

Where the remaining +18 faults per run are: segment metadata (13 pages for 23 slabs: each slab's local bitmap is
2 KiB, two slabs per page, even for a class with one bitmap word), per-class partial pages (about one per class used;
glibc's heap mixes sizes on one page), and the file table's first block (class 24576), left resident when it moves.
The dir stream (class 40960) is not extra: it clears one page and grows only as `getdents64` fills it.

## The change (D-3.30)

`realloc` moving a small block of at least 2 KiB upward forecasts four times the request (REALLOC-GROW). The forecast
was cut to 64 KiB, so ls's file table grew 20800 -> 31200 into a 64 KiB slab block, filled it, and the next move
(70200) copied it into a mapping and left the 64 KiB block resident. A forecast above `MAX_SMALL` is now a large block
of the forecast's length, grown by `remap` afterwards; `keeps_forecast` keeps such a block in place when it is
resized back to the request it was forecast for. Test: `a_mid_size_buffer_grown_by_half_skips_classes` (extended).

## Counts (wl_count, mei = the Skylake-SP build host; faults per 10 runs, lowest of 5)

Static (`WL_LINK=static`, job ls-heap-footprint-counts-static2, adf306f48 vs base 2b0454594): ls-l-enUS 3004 -> 2834
(1.0678x glibc, was 1.132), ls-lR 2784 -> 2614, tar-c 430 -> 427, du 2934 = 2934, sed-s 237 = 237 (its FAIL at 1.1023 is
the same on base: glibc's launch-context heap, WL-NIGHTLY-1121). instructions:u and gating syscalls equal on every row.
Dynamic (ls-heap-footprint-counts, the first commit, same code): ls-l-enUS 3424 -> 3254, ls-lR 3204 -> 3034, du equal,
tar-c 467 -> 470 (+3: tar's buffer past 16 KiB now maps a 68 KiB block plus the large table's first page).

Not measured in this run: the Zen 1 host's row (the brief's 1.10 target there; estimate from -17 faults per run:
3613 -> about 3443 of 3132, about 1.099), the start-up rows on the instruction host (the changed code is reached only by
`realloc` growing a block of at least 2 KiB past 16 KiB, which no start-up path does), the per-call allocator rows
(only `resize_slow`, the moving path, changed; the fused path and `fit` are untouched).

Time next to the counts (coordinator note 02:41Z; `perf stat -r 20` on mei, a build host, advisory), one static
`ls -lR tree`: base 288 faults, cycles:u 44.8M + cycles:k 161.2M = 206.0M; new 271, 42.4M + 156.7M = 199.1M (-3.4%);
glibc 253, 58.0M + 157.0M = 215.0M. instructions:u 88284305 -> 88283059 (glibc 137338371).

Functions changed in crates/rt/src/heap.rs (HEAP-GROWTH-IN-PLACE edits the same file): `forecast_mid` (no cut at
`MAX_SMALL`), new `keeps_forecast`, `resize_slow` (its `Loc::Large` keep condition). Nothing else.

## State and next leg (coordinator note 02:39Z: build design M)

Leg 1 (this): commit adf306f48 (code, test, D-3.30, plants) + this note. Gate ls-heap-footprint-gate3, plants
ls-heap-footprint-plants4 (2 CAUGHT, `forecast-capped` WARN-NO-MSG: caught by the "about four times" assertion, msg
fixed in the plants file since), counts ls-heap-footprint-counts-static2 and ls-heap-footprint-counts (dynamic), all mei.

Exact next step: build design M of docs/plans/HEAP-DESIGN-ANALYSIS.md (branch task/heap-design-analysis; read it
first): slab bitmaps sized by the class's need and packed, still out of band (never in the slab: an overflow must not
reach allocator state). Today: `LOCALS + i * BITMAP_BYTES` (2 KiB per slab, `record_addr`, `rec_at`, `Rec.local`/`remote`
slices of `BITMAP_WORDS`, 24 `local[...]` sites; `slab_base`/`fit` need 256 KiB-aligned slabs; `META` = 256 KiB exactly
with 63 slabs). Target for ls: about 9 of the 13 metadata pages. Keep the cbench_malloc rows (no fast-path cost: counts
before and after). Then rerun gate, plants, static counts (ls-l-enUS ls-lR tar-c du sed-s) with faults and
cycles:u + cycles:k, and hand back. Acceptance: row <= 1.10; record that the residual (about 28 pages on the Zen 1 host)
is per-class pages inherent to segregated storage. Do not redo the attribution: the table above is the before.
Scratch probes (gdb exit-time per-class pagemap, perf -d attribution) are in mei:~/work/LS-HEAP-FOOTPRINT/ (heapmap.py,
hm.sh BIN OUT, pf.sh, pfcls.py, who.sh); not in the tree.
