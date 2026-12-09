# HEAP-GROWTH-IN-PLACE(-2, -3) (2026-12-09)

Branch `task/heap-growth-in-place-3` (continues `-2` and the first run), role keke:~/w/n4 (Zen 1). Merged with
next e0eb6cee9 (9cc890d9f). Files changed against next: `crates/rt/src/heap.rs`, `crates/rt/tests/heap_and_sync.rs`,
plants `handoff/plants/HEAP-GROWTH-IN-PLACE.plants`, record D-3.31.

## Decisions in force
* D-3.31 (runs 1-2): per-slab touched frontier; the current slab's search (`K_END`) stops there; `refill` opens
  the next word, or the cold `reuse_partial` makes the class's partial slab current when >= 64 of its opened blocks
  are free. Fast paths and `alloc_small` unchanged; class table untouched.
* Run 3 re-port onto D-3.32 (per-class bitmap slots): next took head word 7 for the slot (`R_BITS`), and the head
  page has no spare word (64 + 63 x 64 B = 4096). The frontier now lives in `R_BITS` bits 40..64 (`FRONT_SHIFT`;
  a slab's 256 KiB fits in 24 bits). Every slot reader masks it (`bits_off`, new `slot_len`; never-placed tests use
  `bits_off(w) == 0`); `place_bits` keeps it across a slot move; owner writes keep the slot bits (`with_front`,
  Release); trim clears it with `fetch_and`. Writers never overlap (owner while owning; place_bits/trim under the
  home shard lock while unowned). Packing into `R_USED` was rejected: it adds a mask to the local free path.
* The D-3.32 unit test's slot words now carry a frontier (catches an unmasked slot reader).

## Numbers, run 3 (keke, Zen 1, base next e0eb6cee9, head 9cc890d9f; jobs -counts-static, -counts)
| row | static base -> new (x glibc) | dynamic base -> new (x glibc) |
|---|---|---|
| du faults | 3702 -> 3562 (1.111 -> 1.069) | 4102 -> 3952 (1.231 -> 1.186; under held 1.1891) |
| tar-c | 427 = 427 (1.065) | 464 = 464 |
| ls-l-enUS | 3292 = 3292 | 3682 -> 3672 |
| sed-s | 226 -> 227 (+1) | 261 -> 260 |
instructions:u: du -0.25%, others within +-0.01%. Both verdicts PASS (dynamic was red on du before this story).
Gate (affected), plants (9/9 caught), start-up checks (13 layout contracts, full-profile hot_text_products): jobs
heap-growth-in-place-3-gate, -plants, -startup-3 (-startup-2, green, ran as a gate-kind script job: not judged). Job -startup (full `cargo xtask test`) was stopped after its layout
contracts held: s19_1_f_0 ("case orphaned", terminal clauses) failed once there under the full suite; it also failed in
an unrelated job on this host and passed 10 of 10 alone on this head (job -s19). Not heap code.

## sed-s static +1: the cause on the merged head (corrects run 2's)
Not `niji_guard_begin` this time (0x715900 -> 0x716100, same 64 KiB window). Pagemap/perf diff
(~/work/HEAP-GROWTH-IN-PLACE-3/sedpf.sh): hot-group growth `refill` +410 B (0xd63 -> 0xefd) and `make_current`
+290 B (0x2e2 -> 0x404) moves `fill_u8` 0x41fe00 -> 0x41ffc0, so it straddles the 0x420000 fault-around edge (new
page 0x420), and `fwrite_unlocked` from 0x6cf900 into the 0x6d window (pages 0x6c5 and 0x6d0 now fault apart).
Same class as ruling #9651 (text growth across a window edge). Not chased: the frontier step runs at start-up
(every 64 blocks of a class), so moving it out of line trades hot bytes for a function outside the hot group;
unmeasured.

## Not to redo
Run 1's cold `advance` from `alloc_small` measured the same. gdb FinishBreakpoint tracing is too slow; pagemap or
`perf record -e page-faults -d` is the tool. wl_alloctrace.sh ignores WL_LINK=static remotely. Static kits are
`~/wl/kit/<sha>-release` (dynamic `-release-dyn`).

## Next step
Land as is (ruling asked on sed-s +1). Follow-up candidates (post-series list): a `#[cold] #[inline(never)]` form
of the frontier step in `refill`/`make_current` measured on sed-s/ls static faults; the qsort C-comparator layout
trace mode from #9651. Fragility (not this story's): static `ls` `.data.rel.ro` has 32 B of slack before a page.
