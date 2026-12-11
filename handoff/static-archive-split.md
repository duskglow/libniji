# STATIC-ARCHIVE-SPLIT handoff (leg 5, STATIC-ARCHIVE-SPLIT-2 refresh 1)

Branch `task/static-archive-split-2` (origin/next merged at 8504ae853; sync with `--base origin/next`). Role shiki
sh3; kit counts on mei in `~/w/sas2-cnt` (no validation trees on shiki). Job scripts in `work/STATIC-ARCHIVE-SPLIT-2/`
(shiki: `sizes.sh`, `sec9.sh`, `fixcheck.sh`, `weakprobe.sh`, `unwcost.sh`, `gcgap.sh`, `mapdiff.py`,
`pullchain.py`, `clusterattr.py`; mei: `kitcounts.sh`).

## Leg 5: the 35 `cargo xtask test` failures (fixed)

- Cause: with libc.a split, a program's **weak** reference to a libc name resolves only when a strong reference
  takes that name's member. A `pthread_cleanup_push` frame calls `__pthread_unwind_next` weakly, so `s22_cancel`
  (33 conformance clauses) and the static forced-unwind test called address 0. `noproc_diff.c` declares
  `pidfd_getpid` weak (for an older reference C library), so its libniji static link lost three lines.
- Black-box probe (`weakprobe.sh`, `unwcost.sh`): the reference's static link resolves the toolchain runtime's weak
  `pthread_mutex_lock`, `pthread_mutex_unlock`, `pthread_sigmask` always, `__pthread_unwind_next` once
  `pthread_exit`/`pthread_cancel`/`pthread_create` is named, and not `pidfd_getpid` or `__pthread_key_create`.
- Fix: D-22.16 link edge `NIJI_LINK_EDGE_WEAK_NAMES` (crates/boundary/src/posix/s22_threads.rs, `runtime` only:
  the first cfg also matched libm.a and pulled the allocator there) names the four functions; the split's kept
  member carries it, so every static link takes them (~0.5 KiB text for `__pthread_unwind_next`). D-X.242 records it.
  noproc_diff.c declares `pidfd_getpid` strongly on the libniji side (`-DNIJI_PRODUCTS`).
- Test `cxx_throw_products::static_weak_references_find_the_thread_names` (oracle `weak_names.c`), plant
  `weak-edge-drops-one` in `handoff/STATIC-ARCHIVE-SPLIT-2.plants`. fixcheck2: cxx_throw + forced_unwind 13/13,
  s22_threads_clauses 63/63, noproc green.

## The size bar is not met (flag #11308, ruling wanted)

mei kitcounts (code 717c3fc2d): new static text / BASE `--gc-sections` = 1.16 to 2.11 over 18 kit programs; new is
20 to 60 % smaller than BASE's default link; `--version` faults mostly down (printf, ls +2; du, gzip +1). shiki,
same split libc.a: empty main text 749K default vs 312K `--gc-sections`; hello 2.06M vs 0.71M. Causes, from the GNU
ld map's pull chains (`gcgap.sh`, `pullchain.py`, `clusterattr.py`):
1. The start-up cluster members (`.rodata1`: ~130 sections in one member since leg 3; the relro cluster) are taken
   for one constant and pull the closure of all their sections: 300K of the empty main's 541K split text first
   comes through them.
2. The C layer's members (`csys_*.o`) are whole objects: `__printf_chk` takes csys_9.o and 31 more members.
Fix forward (a story of its own): split the C members with the same splitter, and keep the clusters' order
without one member (placement by name).

## Decisions in force (D-X.242, D-22.16)

As leg 4 (splitter, aliases, clusters, window bins, `keys.py stable()`), plus the weak-names link edge above.

## Done (do not redo)

Legs 1-4 (see git log and D-X.242); leg 4's review fixes (SHF_LINK_ORDER links, merged-string fixture, plants).
Leg 5: the weak-reference fix above; fixcheck2 green; mei kitcounts read (table above).

## Open / next step

1. Jobs on the final head (shiki): gate2 (`affected --run`), plants4 (6 plants), then `sec9.sh` (`cargo xtask test`,
   release `so`, hot_text_products, `sizes.sh 8504ae85...`) as `static-archive-split-2-sec9` with `gate 32G`.
2. hot_text_products WARN (#11202): fast BASE vs NEW first localtime_r 34 vs 36 faults; compare release numbers
   (basehot-rel vs sec9's hot_text_products) before calling it a cost.
3. The ruling on #11308 (land as a gain over the default link, or hold for the cluster/C-member steps).
