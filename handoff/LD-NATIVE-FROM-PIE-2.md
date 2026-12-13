# LD-NATIVE-FROM-PIE-2: handoff (continues handoff/LD-NATIVE-FROM-PIE.md)

Branch `task/ld-native-from-pie-2` (on `task/ld-native-from-pie`, base next 2411de3c4). Role shiki:~/w/sh4. Job
scripts in shiki:~/work/LD-NATIVE-FROM-PIE-2/ (startcount.sh, iter.sh, profile2.sh, relsyms.py, relstr.py,
stepcount.c, fold.py); release RAM copies in shiki:/mnt/zram/claude/LD-NATIVE-FROM-PIE-2/startcount/{base,branch}
(branch = the final head's products).

## Decisions in force (legs 1-2)

- The prefix record (D-27.121) is checked once, at entry (`ld::check_prefix`, status 127 and
  `ld.so: the installation prefix record is malformed`); every later use slices it (`Prefix::of_checked`).
- `Prefix::of_record` (leg 2): each path's `/<file>\0` tail is compared as a fixed-size array (`PRELOAD_TAIL`,
  `CACHE_TAIL`, `holds`); the cache path's prefix part is compared only for a non-root prefix (the first path's
  is `dir()` itself). A const assert ties it to the two `CONFIG_FILES`. Test: the record test also alters the `/`
  before each file. Plants: `cache-dir-unchecked`, `preload-tail-unchecked` (11 in the file).
- `search` (leg 2): one `in_dir` call site for the default directories (system dirs or `<prefix>/<libdir>`, one
  `for` over a chain). With two sites (the run-time `is_root()` has both paths live) LLVM inlined `in_dir` and the
  4 callers' `try_open` closures (link, trace::list, dlopen::find, dlsym::start_paths) became vtables: 28 words
  of `.data.rel.ro`, 12 relocated slots, +96 in `relocate_self`. `#[inline(never)]` on `in_dir` did NOT bring
  the code-pointer passing back (measured, iter3: vtables again, +256); not kept.

## Measured (release products, perf stat instructions:u -r 50, 2 rounds; within-job deltas only: base itself moves
## 169014-169215 between jobs with the job's environment)

| head | /bin/true base | branch | delta | job |
|---|---|---|---|---|
| 9d631f3d2 (leg 1) | 169131 | 169427 | +300 | ld-native-from-pie-2-startcount |
| iter1: one in_dir site, old check | 169079 | 169269 | +190 | ld-native-from-pie-2-iter1 |
| iter3: inline(never) in_dir, new check | 169014 | 169270 | +256 | ld-native-from-pie-2-iter3 |
| 875d553fc (final): one site + new check | 169215 | 169429 | +214 | ld-native-from-pie-2-final-count2 |

Single-step profile of the final head (job ld-native-from-pie-2-profile2), total +211: `niji_ld_start` +57 (the
inlined entry check), `niji_machine_equal` +32 (the tail compares still call `bcmp`: not expanded inline),
`relocate_self` +30 (was +126: the 4-entry `SYSTEM_DIRS` table that `search`'s loop now reads, plus a GOT slot
for `__niji_ld_prefix`), `link::finish` +27, `search` +15, `link` +14 (was +91), `c_string` +13, `entry::run`
+13, `expand` +12. **Bar (delta <= 0) not met: DO NOT LAND as is.**

## Open

- RULING NEEDED: the entry check now costs about 89 (+57 inline, +32 in bcmp). Recommend: keep only the
  build-time check (`check_interp_prefix` proves the exact record after every link; the accessors are total)
  plus nothing at entry; the record is the loader's own read-only data (altering it means altering ld.so).
- The branch conflicts with next: `crates/ld/src/search.rs` (next 0add13273 made `trusted_dirs`/`dirs` take
  `ControlFlow`; this branch moved `trusted_dirs` onto `Prefix`) and `validation/code-health-accepted.tsv`.
  Needs a merge of next the brief does not name; it also fixes the report.rs `system_dirs` INFORMATIONAL.
- `hot_text_products` (job ld-native-from-pie-2-startup, head 9d631f3d2, passed) printed WARNs with negative
  page-fault headroom (e.g. init_first_localtime_r 1194 of 1125); not compared with base.
- `NIJI_LIBDIR` stays compile-time.

## Next (exact)

1. Get the ruling on the entry check; with it removed, expect about +122.
2. `SYSTEM_DIRS` table (4 relocations) and the GOT slot: make `search`'s loop read no pointer table (e.g. the
   system dirs as one NUL-separated byte string split at run time), and reach `__niji_ld_prefix` PC-relative
   (hidden visibility in the `.s` that `prefix_object` writes).
3. `link::finish` +27, `c_string` +13, `run` +13, `expand` +12, `search` +15: diff steps2-base.txt and
   steps2-branch.txt per address inside each (profile2.sh writes them).
4. Then gate, plants (handoff/LD-NATIVE-FROM-PIE-2-plants.txt), the §9 start-up checks, iter.sh + profile2.sh.
