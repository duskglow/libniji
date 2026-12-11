# HEAP-ADDRSPACE-RECHECK (GitHub issue #21 re-measured on next): handoff

Branch `task/heap-addrspace-recheck` from origin/next `0fff1f95a`. No product code changed in run 1. Build role
mei `~/w/s3` (Skylake-SP, two nodes). Scratch on mei: `~/work/heap-addrspace-recheck/` (`p21.c` = the issue's six
steps printing VmSize and VmRSS, with an optional `/proc/self/maps` dump per step; `run.sh ROLE WORKDIR [glibc]`;
glibc 2.41 = Debian 13 `libc6`/`libc6-dev` 2.41-12+deb13u5 from `/srv/mirrors/debian`, extracted under `g241/`,
run as a black box: dynamic with its own loader as `PT_INTERP`, static with its `crt1.o`/`libc.a`).
Products: job `heap-addrspace-recheck-so` (`cargo xtask so` at `0fff1f95a`, rc 0).

## Step 1: the probe on next (KiB, VmSize / VmRSS; pinned to node 0's CPUs; 5 runs each, VmSize identical in all)

| step | libniji dynamic | glibc 2.41 dynamic | libniji static | glibc 2.41 static |
|---|---|---|---|---|
| start of `main` | 9408 / 1552 | 4052 / 1356 | 8648 / 828 | 2604 / 584 |
| one `malloc(16)` | 13828 / 1696 | 4184 / 1596 | 13068 / 1084 | 2604 / 648 |
| 200000 x `malloc(96..159)` | 38404 / 3428 | 32036 / 31088 | 37644 / 2884 | 30456 / 30144 |
| free every other | 38404 / 3492 | 32036 / 31088 | 37644 / 2948 | 30456 / 30144 |
| refill with `malloc(120)` | 48644 / 3508 | 33620 / 32652 | 47884 / 2964 | 32040 / 31708 |
| free everything | 48644 / 3508 | 33620 / 32652 | 47884 / 3028 | 32040 / 31708 |
| grow one array to 200000 by doubling `realloc` | 50696 / 5244 | 32104 / 31208 | 49936 / 4828 | 30524 / 30260 |

glibc 2.39 (the host's) for comparison: dynamic 4184 .. 32236, static 2636 .. 30556 (same shape as 2.41).
Dynamic libniji runs through `LD_LIBRARY_PATH=target/niji` (by design `libc.so.6` is never taken from `DT_RUNPATH`,
docs/differences.d `libc-so-6-libm-so-6-...`; wrap `taskset` outside `env`, or `taskset` itself loads libniji's libc).
RSS: libniji is lower at every step. The probe never writes its blocks, and libniji's metadata is out of band, so
RSS counts only the metadata pages. glibc's in-band headers touch every block. The RSS bar (no step worse) holds.

Heap growth over start, KiB (heap only; dynamic = static): libniji malloc1 4420, alloc 28996, refill 39236,
realloc 41288; glibc 2.41 dynamic 132, 27984, 29568, 28052. These are exactly the levels `AS_STEPS` in
`crates/core/tests/heap_meta_products.rs` already pins (HEAP-ADDRESS-SPACE, 11-2x). The heap series landed since
(HEAP-RELEASE-EMPTY-2/-3, HEAP-CLASSES-1K-4K, size classes) changed none of them. Start of `main` went 12768 (11-23)
-> 9408 (dynamic), all outside the heap (below).

## Step 2: every step over glibc + 10%, mapping by mapping (`/proc/self/maps`, dynamic; static the same heap rows)

- **start (+5356 dyn / +6044 static): no heap mapping at all.** Image size: `libc.so.6` maps 5740 KiB of file
  (text 3840, rodata 128 + 1608 + 48, data 116) vs 1948 (1420 text). Its `.bss` is 744 + a 56 KiB PROT_NONE gap. The
  loader maps 536 + 444 `.bss` vs 220. There is a 68 KiB anonymous mapping and a 4 KiB guard. Static: the binary maps
  6036 KiB (text 4228) vs 656 (text 464). Not the allocator's reservation policy: it is code size (a static link pulls in
  most of libc). Needs its own story if #21's start row is to close.
- **malloc1 (+4420 vs +132):** the first segment, `SEG_MIN` = metadata 324 KiB + `SEG_FIRST` 16 slabs x 256 KiB.
  Kept: D-3.22 / the `SEG_FIRST` comment measured that with 2 slabs the locale, tool, strings, mktime, localtime
  and rebind start-up modes grow 1-3 times (one `mmap` each), which would break the "no start-up count worse" bar.
  Address space only, untouched. The structural cause is one 256 KiB slab per size class in use. A smaller first
  slab is a design change of its own, not taken here.
- **alloc (heap +28996 vs +27984, +3.6 %):** over 10 % in absolute VmSize only through start + malloc1 above.
  Mappings: the first segment grown in place to 16452 KiB, a second segment of 12544.
- **refill (+10240 KiB, vs glibc +1584): the cross-class gap, exactly accounted.** The odd blocks freed (sizes
  97..159) are 25000 each in classes 112, 128, 144, 160. `malloc(120)` is class 128, so it reuses only the 25000
  class-128 blocks. The other 75000 take new blocks: 75000 x 128 B = 40 new slabs = 10240 KiB (the second segment
  grows 12544 -> 16384, and a third segment of 6400 appears). The 50000 freed blocks of classes 144/160, 7.4 MB that
  could hold 120 bytes, are never offered. With a spill of up to two classes upward, at most 25000 new blocks
  (class 112 is too small) = ~13 slabs, 3328 KiB, estimated, not measured.
- **free everything:** nothing returned by either libc. libniji keeps all segments' address space; `KEEP_EMPTY`
  (D-3.33) returns pages, not address space.
- **realloc (heap +41288 vs +28052):** the outgrown-realloc part of #21 is FIXED. The step adds only the final array
  (one 2048 KiB large-block mapping, `cap` 262144 x 8, plus one 4 KiB page). Measured: VmSize rises by 2052 KiB
  over `free everything`, so no earlier array's space is kept (`Heap::resize` documents `mremap` for large
  blocks; the path itself was not traced). The rest is the refill gap carried forward, plus the array not being placed
  in freed segment space (large blocks are always their own mapping above `MAX_SMALL`).

## Decisions in force / not to redo

D-3.13 (large keep), D-3.22 (SEG_FIRST), D-3.24 (later segments map one step), D-3.33 (keep empty), ruling
#7493 (the spill: prototype first, measure the per-spilled-malloc slow-path cost), #7494 (done as D-3.24). Do not
redo the measurement above or the accounting. The existing test `the_heap_keeps_address_space_near_its_use`
already IS step 4's regression test (the issue's program, `oracle/heap_address_space.c`, bound per step).
Push-back on step 4's "bound relative to live payload": after `free everything` and at `realloc` the live payload
is 16 B + 2 MiB, while both libcs keep ~28-30 MiB by design. A ratio to live payload either fails glibc's own
level or needs a factor that is looser than the KiB bounds pinned now. Recommend tightening `AS_STEPS`
refill/realloc to the spill's measured level instead, as the test's comment already plans.

## Exact next step (the remaining work: the spill)

1. Prototype the spill (ruling #7493). In `crates/rt/src/heap.rs`, when class c's refill would take a NEW slab (not
   a partial or held one), first try one or two classes up for a partial slab with free blocks. Serve the
   request there with that class's usable size (`malloc_usable_size` reports the larger size; legal). The per-call
   path must not change: the decision belongs only where a new slab would be mapped (`refill` -> `take_slab`). Read
   HEAP-SPILL-COLD-2.md "Not done" first: it found that `alloc_small`/`alloc_hint` stride by `CLASSES[c]`, so a
   spilled block must come back through the general path while c's `K_CUR` is 0.
2. Measure base vs head: this probe (target refill heap <= ~32900, i.e. glibc +10 % on absolute VmSize is not
   reachable while start/malloc1 stand, so state heap growth), `cbench_malloc` rows and `cbench_startup`
   (`cargo xtask bench --compare --counters`), the find walk test. Keep it only if no row is slower.
3. Tighten `AS_STEPS` refill/realloc and `AS_HEADROOM` to the measured level. Plants on the spill decision, the
   gate, counts.
