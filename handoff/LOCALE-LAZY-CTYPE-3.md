# LOCALE-LAZY-CTYPE-3 handoff

* Branch `task/locale-lazy-ctype-3`: `task/locale-lazy-ctype-2` merged with origin/next (`73f10066a`). The p_shell
  traced-probe commit `0b4fd6eab` was reverted here (`ee9332f5f`), because LAYOUT-TRACE-MEASURED (design B) takes it
  from `task/locale-lazy-ctype-2`. The diff against next is the catalog change only: `crates/boundary/src/catalog.rs`,
  `crates/legacy/src/intl.rs` and the guard `s07_locale_clauses::catalog_images_touch_each_file_page_once`.
* Role keke r1. Scratch `keke:~/work/LOCALE-LAZY-CTYPE-3/`: `maps.sh`, `count.sh`, `windows.py`, `base-so`,
  `head-so`, `maps-{base,head}-{1..5}/`, layout bins and signatures of both builds.
* Rulings in force: #12928, #12940, #12964, the coordinator note of 12-16 (land the catalog follow-up under the
  amended #4347), and developer flow section 9 (layout-only allowance, not a blame game).

## Jobs on the final code (`ee9332f5f`; later commits change handoff files only)

* `locale-lazy-ctype-3-gate-5`: static, clippy, `NIJI_SO_CACHE=0 cargo xtask so`, the direct tier, `NIJI_FULL_PROFILE=1 cargo xtask so` (layout
  contracts), and `hot_text_products`. The full `cargo xtask test` is the train's.
  * `-gate` was green on this code (7021 passed, 0 failed; `hot_text_products` 47 passed), but has no tested-content
    record because the `cd` into the role was inside the script.
  * `-gate-2` failed one test, `catalogs_from_both_gencats_are_interchangeable`: `ld.so: libc-by-path.so:
    NIJI_PRIVATE build tag differs`. The role's `target/niji-test/libc-by-path.so` and `gencat` were left by the base
    build in `-counts` (20:13), and the head build did not refresh them. I removed `target/niji-test` and ran
    `-gate-3`, which then failed because the direct tier does not build niji-test products. `-gate-4` runs
    `cargo xtask so` first, but a product cache hit restored the products without `target/niji-test`, and the test
    failed the same way. `-gate-5` builds with `NIJI_SO_CACHE=0` first. Tooling gap: the product cache does not
    restore `target/niji-test`, and the direct tier uses niji-test products as it finds them
    (stale or missing) instead of building the ones this tree needs.
* `locale-lazy-ctype-3-plants-2`: 2 of 2 caught (`handoff/LOCALE-LAZY-CTYPE-3-plants.txt`).
* `locale-lazy-ctype-3-counts` (base built on the same role right after the head) and `locale-lazy-ctype-3-counts-2`.

## Fault map (section 5 method: exact perf fault maps of libc.so.6 text, 64 KiB windows; fast products, explicit loader, `--version`)

Base is origin/next `73f10066a`, head is this branch. Same role and host, built back to back. Each row gave the same
count in 5 of 5 runs:

| libc text windows | ls C | ls en | sed C | sed en | bash C | bash en |
|---|---|---|---|---|---|---|
| base | 21 | 21 | 22 | 21 | 17 | 17 |
| head | 21 | 21 | 22 | 21 | 18 | 18 |

* bash +1, C and en: the added window, 0x2e0000, holds only `__gettimeofday`. In base it sits at 0x2df680, inside
  window 0x2d0000, which bash faults anyway. In head it sits at 0x2e0180. No traced probe calls it, so it lies in
  the cold tail, and the catalog code moved it by 2.8 KB. `layout-bins.tsv` and `hot-text.signatures` are
  byte-identical between base and head. A bash C start does not reach the catalog code. So this is a **layout**
  window, not an own window. The probe that covers it is design B's (LAYOUT-TRACE-MEASURED).
* These six rows are ruling #12940's landing test, not a CI bound, so no `=` value is re-based. The CI start-up
  rows (`hot_text_products`) are green without an allowance.

## Counts (medians of 7, faults / user instructions; three passes)

| | ls C | ls en | sed C | sed en | bash C | bash en |
|---|---|---|---|---|---|---|
| base | 107 / 519020 | 131 / 603843 | 117 / 680549 | 129 / 748397 | 112 / 583086 | 131 / 667621 |
| head | 107 / 519011 | 131 / 603890 | 116 / 680513 | 134 / 748513 | 113 / 583086 | 133 / 667656 |

* User instructions: the C rows are level (within ±100 over three passes). The en rows are above base in every
  pass: ls +47/+47/+136, sed +116/+67/+37, bash +35/+23/+37. That is at most 0.02%. The cause was not
  isolated.
* Syscalls (strace, ls en): head makes 140 against base's 141. The alias file's `pread64` is gone, which is the
  change's gain.
* User plus kernel instructions (en rows, two passes): ls +7k/+12k, sed -7k/+24k, bash +5k/+10k. Kernel counts move
  by ±10-20k between runs, so they are inconclusive.
* Fault totals are within the ±4-8 run-to-run band. The exact maps above decide.

## Open question

The en rows cost about 20-140 more user instructions for one syscall fewer (RULING NEEDED in the hand-back).

## Exact next step

Coordinator: rule on the en user-instruction delta. If accepted, the branch lands as it is. If not, profile one
ls en start of base and head with callgrind and look at `intl::Host::load_text` and its callers. Do not redo the
maps: the added window is layout.
