# LD-START-TABLE-WALKS: stop walking libc.so.6's whole tables at each dynamic start

Branch `task/ld-start-table-walks` from origin/next f67e895ae; role keke `~/w/r1` (Zen 1 host, AMD EPYC 7551).
Brief: ~/state/briefs/LD-START-TABLE-WALKS.md. Leg 1 measured, chose the design, and committed change A (not yet
measured or gated).

## Premise check (step 1): HOLDS after LOCALE-ARCHIVE-LOAD-COST
Kit: keke `~/work/ld-start-table-walks/` (`meas.sh PRODUCTS OUT [prof]`, `attr.sh`, `attr.py`, `stc.c`).
`base/` = products of origin/next f67e895ae (fast profile, `cargo xtask so`). User instructions (stc, median of 31,
ASLR off, every run identical to a few instructions) and faults:

| row | libniji (base) | glibc 2.39 | gap |
|---|---|---|---|
| printf '%s %d %x\n' a 1 1 (coreutils, PT_INTERP rewritten) | 250,526 / 87 faults | 150,551 / 59 | +99,975 |
| ls --version | 645,015 / 135 | 345,236 / 78 | +299,779 |
| empty main (n0) | 170,165 / 65 | 96,355 / 50 | +73,810 |
| printf, LANG=C.UTF-8 | 250,526 / 87 | 327,173 / 78 | -76,647 |

Profile: `perf record -F 6000` (frequency mode, weighted by period) over 10,000 printf starts. Fixed periods
(`-c`) are WRONG on this host: with -c 997 the 8000/s sample-rate cap throttles (biased to early code); with -c
39989 the identical instruction stream of each start aliases onto the same few instructions. Frequency mode
totals 254.7k/start against the exact 250.5k. ld.so 221k/start; by function (innermost frame, addr2line):
quick_target 73.6k, reloc::pass1 21.4k, Dynamic::hashed_string 18.7k, **GnuHash::symbol_count 11.2k**,
niji_machine_memmove 9.9k, Dynamic::once 8.7k, link 7.4k, **Verdefs::has_hashed 6.6k**, **fill_wants 6.4k**,
**Verdefs::next 6.3k**, **versym_versions 5.4k**, **Vernauxes::next 3.8k**, check_versions 2.2k, def_name 2.1k,
def_name_from 1.7k, Verneeds::next 1.5k. Table walks (bold) ~40k of the ~100k gap. Symbol resolution itself
(quick_target + hashed_string + pass1 ~114k) is the bigger item: NOT this story (LD-SYMBOL-INDEX-MEMO).
libc.so.6: 2,053 GNU buckets, 44 verdefs; target CPU is baseline x86-64 (SSE2), so the bucket scan's unsigned
min/max is emulated (~5.4 instructions per bucket).

## Decisions in force
- `symbols::Object` has a static size assert (0x128, a field cost a stack page): no per-object caches in it.
- Keep every answer and every error identical (fast path returns only when provably the old answer; else old code).
- A (committed 1162e6f63): `GnuHash::symbol_count` takes the last non-empty bucket as the top, walks its chain,
  then one branch-free pass checks every bucket is 0 or in [symoffset, count); otherwise the old scan.
  Proof sketch in the doc comment. Expected about -6k to -8k per start (to measure).

## Exact next steps
1. Done in leg 1: job `ld-start-table-walks-ldtest` on 1162e6f63 green (clippy -p niji-ld clean; elf_tables,
   elf_readelf_parity, reloc, ldso_link 66 passed). Earlier kit jobs (so-base, counts-base*, prof-base*) are measurements only.
2. B: `reloc::fill_wants` (runs once per relocation pass per object, twice for libc.so.6 if it has a deferred
   IFUNC pass) walks verneeds then verdefs through the checked iterators. When `me.vers` is Some, the tables
   passed `check_verdefs`/`check_verneeds` in `Object::build`, so read the records at fixed offsets (LE only:
   the quick path is LE) into the same `ent` (needs first, then defs; first index wins; `place` = offset<<8|len,
   len 1..=255, offset < 2^24); any anomaly -> the old walk.
3. C (if budget allows): `check_versions_live` calls `has_hashed` per aux over the provider's defs (8 auxes x 44
   defs for printf). Walk the provider's defs once into a stack list (stop where has_hashed would stop), then scan it.
   Keep "found only" (test `reloc_version_check_hashes_never_change_the_answer`).
4. Build (`cargo xtask so`), copy products to `~/work/ld-start-table-walks/head`, run `meas.sh head out-head prof`
   and `attr.sh`; per-phase table before/after.
5. Tests: extend elf_tables for symbol_count (unsorted buckets where the last bucket is not the highest; a bucket
   past the candidate's chain; all empty; a bucket below symoffset) matching the scan; plants file
   `handoff/LD-START-TABLE-WALKS-plants.txt` (e.g. drop the `v != 0` term, `>=` -> `>`, skip buckets_inside).
6. Lower `DYN_START_RATIO` rows in crates/core/tests/data/hot_text_bounds.tsv by the measured gain (all
   CPU rows: the change is CPU-independent in count; fast and release; history comment in its block).
7. Gate (direct tier), plants, and the §9 start-up checks (`cargo xtask test`; full-profile so +
   hot_text_products); layout-bins diff against the base (loader growth note: no traced ld.so layout yet).
