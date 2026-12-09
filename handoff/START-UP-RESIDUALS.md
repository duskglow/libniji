# START-UP-RESIDUALS: loader stack (F-04) cut; the 3-library residual re-measured

**State:** branch `task/start-up-residuals` from origin/next 70c0bf170. Code commit 2421cb08f (link.rs), bound and
plants 41cb09a23, then this note and `handoff/reports/START-UP-RESIDUALS.json`. No new D-row: a frame split and a
buffer removed, no behaviour or interface change.

## What changed (`crates/boundary/src/ld/link.rs`)

* `link` ends by calling `finish` (`#[inline(never)]`): static TLS, versions, symbol views, relocation, RELRO,
  initialisers, entry. Its tables (`syms`, `hooks`, `mods`, `placed`, `global`, `biases`) are no longer on the stack
  while `link` searches for and opens objects, the start's deepest chain.
* The path the search stops at is kept in the `PathStore` inside `try_open` (`at_path: &'static [u8]`), not copied
  through a 4 KiB `PathBuf` in `link`'s frame and then into the store. Side effect: a *refused* candidate's path is
  also kept in the store (a few bytes in the store's mapping, only on the refusal path).
* The secure-mode preload search (`trusted_search`, its own `PathBuf`) is `#[cold] #[inline(never)]`.

## Numbers (shiki, Haswell-EP E5-2697 v3, release products `NIJI_FULL_PROFILE=1`, kit = STARTUP-REPROFILE meas.sh
plus a 1-library program and a stack probe; ASLR off; median of 101, 3 rounds, every round identical)

| program | base user / kernel / faults | after user / kernel / faults | glibc 2.39 user / kernel / faults |
|---|---|---|---|
| empty main n0 | 159,539 / 657.9k / 61 | 159,199 / 649.6k / 59 | 98,324 / 575.2k / 50 |
| 1 library n1 | 188,615 / 752.3k / 66 | 188,274 / 744.0k / 64 | 111,275 / 700.9k / 56 |
| 3 libraries n3 | 243,536 / 935.2k / 74 | 243,179 / 926.6k / 72 | 135,036 / 888.1k / 66 |
| `/bin/true` | 198,379 / 658.9k / 61 | 198,048 / 650.3k / 59 | 124,663 / 576.7k / 50 |

Stack at `main` (sp.c: `[stack]` Rss, deepest written byte below the top): base 44 KiB / 41,128 B, after 36 KiB /
33,304 B, glibc 8 KiB / 6,176 B (same with 3 libraries). Frames (objdump, probes counted): `link` 20,216 -> 9,960 B,
`finish` 9,096 B (not under the search), `search` 8,424 B, `niji_ld_start` 4,680 B.

## (a) the +12.1k with 3 libraries (#8477)

Still a gap, now as a per-object slope: libniji (n3-n0)/3 = 27,999 user instructions per library, glibc 12,237;
n1-n0 29,076 vs 12,951. System calls per library are not the cause (libniji +10, glibc +14 or +16). Attribution
**not measured**: Haswell has no Intel PT, the build hosts have no valgrind; a fixed-period perf profile aliased on the
deterministic start (totals 75-107k against 160-244k) and a varied-period attempt lost its symbols. Indicative only
(aliased): the per-library slope sits in image_object / Elf::dynamic / check_table / image_tables (header and dynamic
table validation), symbols::Object::new, search (each `PathBuf::default()` zero-fills 4 KiB; a search makes 3-4),
rendezvous_start and memmove.

## Gate and checks

Gate `start-up-residuals-gate` (precheck + direct tier): rc 0, 7 suites, 380 passed, 0 failed. Plants
(`handoff/START-UP-RESIDUALS-plants.txt`, `cargo xtask plants`): 2 CAUGHT (origin-path-dropped by
`ldso_search_steps_match_reference`; finish-edges-dropped by init_order), 1 SURVIVED: trusted-slash-dropped (the
moved secure-mode preload search). `preload`'s secure test checks only refusals; the positive case (a set-user-ID
library in a trusted system directory loads) needs root, so this moved code has no test here; that run
(`start-up-residuals-plants`) is superseded by `start-up-residuals-plants-2` with the two catchable plants. Also run:
start-up checks `start-up-residuals-startup` (`cargo xtask test`, then `NIJI_FULL_PROFILE=1` so and hot_text_products,
40 passed on this Haswell-EP host, so with the tightened row): rc 0. All jobs ran on 41cb09a23; later commits are
handoff/ only.

## Bounds

`DYN_START_RATIO/Haswell-EP` release 16524 -> 16489 (the measured -340). Fast and other CPU models not measured,
unchanged. The fault bounds (`DYN_RATIO/*`) were not re-measured with their own probe: not tightened.

## Next step

1. Attribute (a) on a PT host (Skylake-SP, kit `meas.sh ... pt`) per phase; candidates above.
2. F-04 rest: `search`'s two 4 KiB `PathBuf`s (8.4 KiB) are now the largest frame on the deepest chain, then
   `niji_ld_start`/entry (~4.7 KiB each). A caller-supplied scratch path or a smaller buffer would take ~2 more pages.
3. Do not redo: fixed-period sampling (aliases); `env -i ... setarch` (runs the host setarch under libniji's libc).
