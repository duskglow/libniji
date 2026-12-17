# CATALOG-MAP-FALLBACK handoff

Branch `task/catalog-map-fallback`; code commit `15d6cef2e` (later commits change handoff files only). Role keke n1.

## What changed (crates/boundary/src/catalog.rs `image_of`)

* A refused file mapping now takes the copy path (`copy_of`); no catalog that can be read is reported ENOMEM.
* Nothing is read through the mapping at load time:
  * size not a multiple of 4096: mapped, image `len = size + 1`; the NUL is the zero the kernel puts after the file
    in its last page (POSIX `mmap`). No read call (one fewer than the old pread probe; the same as
    LOCALE-LAZY-CTYPE-3 on terminated files). Unterminated off-page catalogs are now mapped, not copied.
  * size a multiple of 4096: last byte read with `pread` (cannot fault); NUL: mapped; else, a short read or an error:
    the copy (a short copy if the file shrank).
* The alias path (`load_text`) is untouched, so the en start's pread count is unchanged by construction.
* selftest hooks: `FAIL_FILE_MAP` (the real mmap is called with no mapping type: EINVAL),
  `EMPTY_AFTER_FSTAT` (the load truncates the file after its fstat).

## Tests

* New `crates/boundary/tests/catalog_map_fallback.rs`: refused mapping gives the copy's bytes for small/page-sized,
  terminated/unterminated catalogs (no file mapped); a file emptied after fstat gives a short copy (page-sized) or
  an unread mapping (small), never a signal (forked child).
* `crates/core/tests/s07_locale_clauses.rs` `catalog_images_touch_each_file_page_once`: expectations updated (outside
  the brief's Touches, but the behaviour it pins changed): off-page catalogs mapped with 0 reads; images end with
  the page's zero.
* Plants: `handoff/CATALOG-MAP-FALLBACK-plants.txt` (3).

## Open / notes

* The image's NUL for an off-page file lives in the page cache's tail: if another process appends to the file while it
  is mapped, that byte becomes file data. That is the same class as an in-place rewrite of a mapped catalog (already
  outside the check); catalogs are installed by rename. Not a new trust surface (catalogs are outside the
  trusted-files model), noted for the reviewer.
* Later lookups in a mapped catalog that is truncated still fault (unchanged; the review called it the same in kind).
* No decision row added (local detail, documented in the code under D-7.5); add one if the reviewer wants it.

## Next step

None if the jobs are green.
