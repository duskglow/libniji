# LD-NATIVE-FROM-PIE-2: handoff (continues handoff/LD-NATIVE-FROM-PIE.md)

Branch `task/ld-native-from-pie-2` (on `task/ld-native-from-pie`, base next 2411de3c4). Role shiki:~/w/sh4. Scratch
(chisato): ~/w/.scratch/LD-NATIVE-FROM-PIE-2/ (startcount.sh; job copy in shiki:~/work/LD-NATIVE-FROM-PIE-2/).

## What this leg changed (review CR-LD-NATIVE-FROM-PIE-R1, ruling #11984)

- BLOCKING 1: the loader checks its prefix record once, at entry (`ld::check_prefix` in `niji_ld_start`, right after
  the self-relocation; status 127 and `ld.so: the installation prefix record is malformed`). Every later use
  (`ld::prefix()` = `Prefix::of_checked`) only slices the record: `Prefix` is one `&[u8; 256]`; `dir()`,
  `is_root()`, `preload_path()`, `cache_path()` read the u16 length and slice (total: never read past the record).
  The record now holds each of `search::CONFIG_FILES` whole (`<prefix>/etc/ld.so.preload\0<prefix>/etc/ld.so.cache\0`),
  so `read_cache` opens `cache_path()` directly (no `PathBuf`, no join). Longest prefix: `PREFIX_MAX` = 109 bytes
  after trimming (was 235).
- BLOCKING 2: D-27.121 states the measured build cost (82-97 CPU-s, 70-73 s wall, fast profile) and the new design.
- Review notes: `of_record` checks absolute / no trailing `/` / no NUL and each path; its doc says the padding is not
  read. `run_ldso_trace` now runs `check_interp_prefix`. `tag_object` and `prefix_object` share `data_object`.
  search_cache.rs and ldso_search.rs read `NIJI_PREFIX` at run time (as `cargo xtask so` does), not `option_env!`.
- New test `ldso_refuses_a_malformed_prefix_record` (ldso_search.rs): a copy of the products' interpreter with the
  record's length byte corrupted exits 127 with the message, even for `--version` (copy and patch done by child
  processes, so no ETXTBSY). `preload_path_is_the_prefixed_join` became `config_paths_are_the_prefixed_joins`
  (both paths, each refused alteration, padding not read).

## Measured

Start-up, release products (`NIJI_FULL_PROFILE=1 cargo xtask so` in RAM copies; base = merge base 2411de3c4),
`perf stat -e instructions:u -r 50`, two rounds, through each tree's interpreter with `--library-path` at its
products (jobs ld-native-from-pie-2-startcount, -nocheck):

| program | base | branch (9d631f3d2) | branch without the entry check |
|---|---|---|---|
| /bin/true (libc only, pinned) | 169131 / 169131; 169119 / 169117 | 169427 / 169427; 169418 / 169418 (+300) | 169287 / 169286 (+169) |
| /usr/bin/curl --version (3 DT_NEEDED, reads the cache) | 13588752 / 13590142 | 13581748 / 13587369 | - |

curl's run-to-run noise (about 1500-7000) is larger than any loader delta: it decides nothing. **Bar (delta <= 0) not
met: DO NOT LAND as is.** Per-use cost no longer grows with libraries or dlopen calls (one check, then slices).

Exact per-function profile (job ld-native-from-pie-2-profile: `stepcount`, a ptrace single-step counter of the
interpreter's own instructions, scratch stepcount.c/fold.py/profile.sh; copies in shiki:~/work/LD-NATIVE-FROM-PIE-2/,
steps-*.txt and nm-*.txt there), /bin/true, branch minus base:
`relocate_self` +126, `niji_ld_start` +111 (+22 without the check: the check is inlined there), `link` +91 (+97
without), `niji_machine_equal` +63 (0 without: the check's slice compares), `search` +22, `c_string` +13, `entry::run`
+13, `expand` +12. `.data.rel.ro` grew 0xff8 -> 0x10d8 (+224 bytes = 28 pointers): the +126 in `relocate_self` is
28 more self-relocations, present with or without the check.

## Jobs (head 9d631f3d2; the handoff commit after it changes no code)

precheck-equivalent ld-native-from-pie-2-check2 (clippy, static, search_cache, xtask so:: tests: green); gate
ld-native-from-pie-2-gate (17 suites, 1385 passed, 0 failed, 0 skipped); plants ld-native-from-pie-2-plants (9 of 9
CAUGHT); start-up checks ld-native-from-pie-2-startup (`cargo xtask test`, full-profile `so`, `hot_text_products`;
running at hand-back); counts ld-native-from-pie-2-startcount, ld-native-from-pie-2-nocheck (variant),
ld-native-from-pie-2-profile. Step-0 check on the inherited head: ld-native-from-pie-2-pre0 (green).
SUPERSEDED: ld-native-from-pie-2-check1 (unused imports in image.rs; fixed in 9d631f3d2).

## Open

- report.rs `trusted_dirs` closure returns true (stops after the first directory) for `path.system_dirs`:
  pre-existing, INFORMATIONAL (unchanged).
- `NIJI_LIBDIR` stays compile-time.

Next: the next leg, in order (each re-measured with startcount + profile, no row slower):
1. Find the 28 new `.data.rel.ro` pointers (dump the section of base and branch and match words to `nm` symbols:
   likely `dyn FnMut` vtables of the reshaped `trusted_dirs`/`dirs` closures, `CONFIG_FILES`'s slice table, or panic
   `Location`s of new code) and remove them (e.g. generic `impl FnMut` instead of `&mut dyn FnMut`, `CONFIG_FILES`
   not read at run time: fixed offsets for the two paths). Expected about -126.
2. The entry check (about 150: inlined compares plus `niji_machine_equal` calls): compare fixed-size arrays the
   compiler expands inline (`<prefix>/etc/...` tails are constants), or RULING: keep only the build-time check
   (`check_interp_prefix` proves the exact record after every link; the accessors are total) plus `len <= PREFIX_MAX`.
3. `link` +91, `search` +22, `expand` +12, `c_string` +13, `run` +13: diff the step counts per address
   (steps-base.txt / steps-branch.txt) inside those functions to see which lines execute more.
4. Then gate, plants (handoff/LD-NATIVE-FROM-PIE-2-plants.txt), the §9 start-up checks, startcount + profile.
