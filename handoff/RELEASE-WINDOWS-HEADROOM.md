# RELEASE-WINDOWS-HEADROOM handoff

**Branch** `task/release-windows-headroom` (base origin/next 708066bb3). Role keke:~/w/n1. Report:
`handoff/reports/RELEASE-WINDOWS-HEADROOM.json`; plants `handoff/RELEASE-WINDOWS-HEADROOM-plants.txt`.

## What the release layout shows (NIJI_FULL_PROFILE=1 so, window bins of the static probe)

| revision | bin 0 (all modes) | bin 2 (locale, tool, strings phase) | joint headroom | locale / tool |
|---|---|---|---|---|
| a1083f48d (before train 1163) | 63880 / 64512, headroom 632 | 65153 / 65536, headroom 383 | 1015 | 2/2, 2/2 |
| next 708066bb3 (train 1163) | 64328, headroom 184 | 65473, headroom 63 | 247 | 2/2, 2/2 |
| this head | 64328, headroom 184 | 65153, headroom 383 | 567 | 2/2, 2/2 |
| head + task/go-tls-empty-image (scratch) | 64328, headroom 184 | 65153, headroom 383 | 567 | 2/2, 2/2 (green) |
| head + task/heap-release-empty-2 (scratch) | 64264, headroom 248 | 65473, headroom 63 | 311 | 2/2, 2/2 (green) |

Train 1163's growth in these bins is HEAP-GROWTH-IN-PLACE-3: `Heap::refill` 3427 -> 3837, `make_current` 738 -> 1028,
`place_bits` 497 -> 532 (all bin 0); nothing else in bins 0-2 changed size.

Why re-binning cannot help: every member of bin 0 is run by locale and tool; bin 2 is locale/tool sections plus about
6.1 KB of the strings mode's measured-phase kernels (`niji_machine_compare`, `memchr_entry`, `strncmp`, `strcpy`, ...),
which may only sit where the strings warm-up runs (bins 0 and 2). All function entries are 64-byte aligned (D-4.33),
so the padding (about 5.8 KB over the two bins) does not depend on order. locale and tool are at their lower bound
(2 windows); the joint headroom is the only room, whatever the planner does.

## The change

`Heap::refill`'s in-place growth branch (runs only once a current slab's opened words are full; no start-up path
reaches it) moved into `Heap::grow_in_place` (`#[cold]`, `#[inline(never)]`); refill keeps the test. refill
3837 -> 3501 bytes (release); grow_in_place is not traced into any bin; `__libc_free` moved from bin 2 into bin 0.

## Open (rulings in the hand-back)

* 1 KiB per bin is not reachable by moving code out of the hot path cheaply. Options: (a) D-4.33 amendment: hot-group
  members that are not exported entries get 16-byte alignment (about 4 KB back over bins 0 and 2, durable);
  (b) strings budget 0 -> 1 (its 6.1 KB of phase kernels leave bin 2); (c) cold-split the locale path's
  rarely-run code (find_named's directory search is inlined, about 1-3 KB, but it is the load path of hosts without
  a locale-archive, so measure on the Skylake-SP host first: its locale ratio has no slack).
* Headroom warning (not written): in `binbudget::verdict`, a non-blocking `HEADROOM WARNING` line when a bin that a
  mode with a non-zero budget uses has less than 1024 bytes left, naming the bin, the modes and the largest members.

## Not to redo

The layouts above (keke, release); the coordinator's fast dyn-start ratio per branch (hand-back).
Jobs: rel-base, rel-prev, rel-head, rel-hgo, rel-hheap, dyn-{next,ngo,nsk,nld,nsm}, plants-2, gate.
Scripts: keke ~/work/RELEASE-WINDOWS-HEADROOM/{rel,relso,relhot,fastratio}.sh.
