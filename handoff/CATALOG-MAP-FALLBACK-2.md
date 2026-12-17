# CATALOG-MAP-FALLBACK-2 handoff

Branch `task/catalog-map-fallback-2` (stacks on `task/catalog-map-fallback`); code head `00b6dc784`. Role shiki sh3.

## Decisions in force

* Ruling #13312, option (a): a mapped catalog truncated or emptied in place can raise SIGBUS when it is parsed
  or read, like any mapped file (catalogs are installed by rename). The mmap-failure fallback is the real fix and
  stays. No "never a signal" claim anywhere.

## What this run changed

* `crates/boundary/src/catalog.rs` `image_of`: the doc no longer claims a fault-free load or credits the pread with
  fault safety (the pread only picks map or copy for page-sized files), and it states the in-place truncation
  residual. Uses `niji_kernel::mem::PAGE_SIZE` instead of a local `PAGE` (review note 3).
* `crates/legacy/src/intl.rs` `Image`: lists the third NUL route (the zero after the file in its last page) and
  says `len` may exceed `map_len` by one (review note 1).
* `crates/boundary/tests/catalog_map_fallback.rs`:
  * `catalog_emptied_after_fstat_gives_a_short_copy` (renamed from `..._never_faults`) goes through `catopen` and
    `catgets`: the untouched page-sized catalog opens mapped and gives its message; once emptied after `fstat` it is
    not mapped and `catopen` returns `(nl_catd)-1` with EINVAL, with no signal. The doc states the off-page
    residual. Verified on shiki with a scratch edit (not committed): a 4000-byte fixture makes the child die with
    signal 7 (SIGBUS), so the residual is real and the doc is accurate.
  * The refused-mapping test drops the FILE_MAPS check that could not fail (note 4); both tests remove their temp
    directories (note 4).
* Corrected the claims in `handoff/CATALOG-MAP-FALLBACK.md` and `handoff/reports/CATALOG-MAP-FALLBACK.json`.
* Plants: `handoff/CATALOG-MAP-FALLBACK-2-plants.txt` (3, all CAUGHT): refused-map-missing,
  page-sized-unprobed (the page-sized path maps without the pread: the emptied child faults), short-read-as-nul.

## pread64 counts (review note 2), measured

Static program, catopen+catgets+catclose of one catalog, `strace -f -e trace=pread64,mmap`, shiki:

| catalog | merge base f4e137897 (LOCALE-LAZY-CTYPE-3) | this head |
| --- | --- | --- |
| none (start only) | 0 pread64, 1 mmap | 0, 1 |
| 42 B (off-page) | 0, 3 | 0, 3 |
| 4096 B, NUL-ended | 0, 3 | 1, 3 |

Jobs: catalog-map-fallback-2-counts-base (baseline, role synced from a clean merge-base worktree) and
catalog-map-fallback-2-counts (head). Off-page catalogs (4095 of 4096 sizes): unchanged. A page-multiple
catalog pays one pread64 (it chooses map or copy, which keeps the short copy the test pins; it gives no fault
safety, since the parse then reads the same byte through the mapping). Kept under the ruling; dropping it
would mean the page-sized emptied case also faults.

## Gate

Gate catalog-map-fallback-2-gate on 00b6dc784 (listed as SUPERSEDED in the hand-back, with this reason): one red, `hot_text_products::init_dynamic_empty_main_stays_within_its_instruction_bound`
(fast profile, Haswell-EP row `DYN_START_RATIO` 13655: measured 12233, more than 10% under, "tighten"). An
empty main never loads a catalog. The same test fails identically (12233) at the merge base (job catalog-map-fallback-2-products-base-2), so it predates this branch; flagged #13315 (any Haswell gate selecting niji-products hits it). Not tightened here.

## Next step

Nothing in the code. The gate red waits on #13315 (tighten the Haswell-EP DYN_START_RATIO fast row on next, or a ruling); after that no step is left.
