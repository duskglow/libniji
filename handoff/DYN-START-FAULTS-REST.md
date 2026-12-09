# DYN-START-FAULTS-REST: the dynamic start's fault map; the loader stack's top 8 KiB cut

**State:** branch `task/dyn-start-faults-rest` from origin/next acbb9cfdc. Code 252aee9a2 + e7df18547 (precheck
fixes), then this note and `handoff/reports/DYN-START-FAULTS-REST.json`. No D-row: a buffer and a copy removed,
no behaviour or interface change (the vector limit and its refusal are unchanged).

## Fault map (keke, Zen 1 EPYC 7551; base acbb9cfdc release-dyn kit `ls --version`, ASLR off, empty env)

libniji 90 faults vs glibc 64 (1.10x = 70). Script: keke `~/work/dyn-start-faults-rest/fm.sh OUT NAME PROG ARGS`
(strace + `perf record -e page-faults -c 1 -d`, classed by mapping with `handoff/LD-START-MAPS/kit/pfclass.py`).

| class | libniji | glibc | touchers |
|---|---|---|---|
| heap anon mapping | 11 | ~3 (brk) | `Heap::first_cache` 2, `Heap::refill` 4, then one page per size class at 256 KiB strides (catalog::bind, conv::internal_move x2, intl::intern, copy_avx2) |
| stack | 8 | 1 | niji_ld_start, entry::run, link (2 probes), image_spans, finish (2 probes), fill_wants |
| libc RELRO (relocated) | 7 | 5 | reloc::pass1, relr_checked: dense (150-255 relocations per page), not cuttable without shrinking it |
| libc `.data` | 6 | 2 | relocated objects on 5 scattered pages (0x4c6 1 reloc, 0x4da 6 h_errlist, 0x4de 8, 0x4e0 8, 0x4e1 60), EARLY_DONE 0x4df |
| libc bss anon (752 KiB) | 7 | 6 | early_init x2, process::secure x2 (read then write, same page), intern_name_locked, __cxa_finalize, memmove |
| extra anon mappings | 2 | 0 | ld.so 16 KiB scratch (memmove), libc's 68 KiB MAP_STACK (`start_under_niji_ld`) |
| ld.so text / data / anon | 5 / 4 / 3+2 | 3 / 4 / 3 | |
| libc text | 18 | 18 | |

Coordinator ruling on #9576: no heap changes here; heap rows posted (team #55) for HEAP-CLASSES-1K-4K and D2-D5.

## What changed

* `niji_ld_start` reads the auxiliary vector in place (`auxv_len` keeps `read_auxv`'s 256-word limit and its
  refusal; `auxv_view`). Secure mode's move copies it in `secure_move` (cold) before clearing the environment;
  program mode reads its own copy right before its rewrite (`Start` no longer carries a 2 KiB copy).
* `run` opens `niji_ld::search::PRELOAD_PATH` (joined at build time exactly as `prefixed` joins it; a const assert
  keeps it within PATH_MAX) instead of building it in a 4 KiB `PathBuf` that stayed live across `link`.
* Test: `search_cache.rs` `preload_path_is_the_prefixed_join`.

## Numbers (keke, release products, base kit programs repointed at the products, 5 runs each, all identical)

| program | base faults / user instr | after | glibc |
|---|---|---|---|
| `ls --version` | 90 / 306,360 | 88 / 305,509 | 64 / 198,907 |
| `printf '%s %d %x\n' a 1 2` | 79 / 243,661 | 77 / 242,796 | 59 / 159,325 |

Frames: niji_ld_start 4,680 -> 664 B, entry::run 4,344 -> 296 B (link 9,960 and finish 9,096 unchanged).
Target 1.10x (70) not reached: 88. Loader-only cuts left are worth about 8 more (below); the heap's 8 are the rest.

## Next steps (in order of expected gain)

1. `finish` (9.1 KiB: 16-entry inline symbol views, 296 B each) and `link` (10 KiB: 16-entry `Obj` tables): about
   2-4 pages. LOADER-OBJECT-RECORD is changing these same tables (records in a 16 KiB static arena); do it after it
   lands, e.g. the start tables in that arena so only used entries are touched (no probes, no full-table fill).
2. Real (bare-name) programs: `link` -> `search::search` (8.4 KiB, two `PathBuf`s live) -> `dirs` 4.2 KiB /
   `read_cache` 4.1 KiB is deeper than the kit's absolute-path chain; one buffer, the rare branches `#[inline(never)]`.
   The kit `ls` cannot measure this (absolute DT_NEEDED); use a bare-name program.
3. libc `.data`: put the relocated writable objects together (next to RELRO or in `.data1`), about -3; layout
   territory (so.rs `move_startup_state`, D-X.64).
4. `process::secure`'s read-then-write double fault on one bss page (-1); the 68 KiB MAP_STACK and the ld.so 16 KiB
   scratch mapping (-1 each, if they can join existing pages).

Do not redo: the f67e895ae kit is pre START-UP-RESIDUALS (frames differ); `meas.sh` there repoints the base kit's
`ls`/`printf` (same-length path rewrite) at `~/w/n2/target/niji` products.

## Gate, plants, start-up checks (keke)

* Precheck `dyn-start-faults-rest-precheck-3` GREEN; gate `dyn-start-faults-rest-gate` (direct tier): rc 0, 8 suites,
  418 passed, 0 failed (tree e7df18547; later commits are handoff/ only).
* Plants `dyn-start-faults-rest-plants-3`: 4 CAUGHT, 0 SURVIVED (`handoff/DYN-START-FAULTS-REST-plants.txt`). No
  plant for `secure_move`: no AT_SECURE in the RAM plants directory (`plants-2` stopped at that baseline).
* Start-up checks `dyn-start-faults-rest-startup` (`cargo xtask test`, `NIJI_FULL_PROFILE=1` so, `hot_text_products`):
  pending at hand-back.
* Bounds: not tightened yet. The `DYN_RATIO/*` fault rows (true 1355, tool 1440, locale 1410 thousandths) are
  measured by that job's `hot_text_products`; tighten each to its measured value from that log (next leg or
  verifier). The kit rows moved -2 faults of ~64 (about -30 thousandths).
