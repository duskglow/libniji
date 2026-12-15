# LOCALE-LAZY-CTYPE handoff

* Branch `task/locale-lazy-ctype`, stacked on `task/locale-start-footprint-2` (`ab744a128`, merged into next as `e1700dab7`). Role
  shiki sh4. Scratch `shiki:~/work/LOCALE-LAZY-CTYPE/` (`count.sh`, `rec.sh`, `base-so/`, `rec-base-*`, `rec-proto-*`).
* Rulings in force: #12928. The #3348 checks stay at load: a broken locale still makes setlocale/newlocale return
  NULL. Build-only laziness may land only if it saves at least 3 faults per en start on ls, sed and bash. Checks may
  move to the header only at the same strength. The catalog.rs follow-ups from the -2 review are part of this story.

## Step 1 measurements (base `ab744a128`, shiki, system ls/sed/bash `--version` through the products' loader)

Medians of 7 runs (faults / user instructions):

| | ls C | ls en | sed C | sed en | bash C | bash en |
|---|---|---|---|---|---|---|
| libniji | 117 / 541k | 145 / 631k | 127 / 707k | 144 / 779k | 123 / 610k | 143 / 694k |
| glibc | 80 / 351k | 90 / 504k | 83 / 490k | 95 / 656k | 99 / 412k | 110 / 574k |

perf-stat fault totals move by +-4 between runs, so the decisions below use per-page fault maps, which are exact.
ls en, en-only pages:
* archive, 9 pages: find_named 2, replace 2, LC_CTYPE table checks 3 (`CtypeFile::parse`, ctype file +0x25000,
  +0x52000, +0x65000), Collate::parse 1, fill_table 1;
* perm chunk, 3 pages: memset, intern_locked, copy_avx2.

Callgrind (keke, kit-final ls en): `CtypeFile::parse` 8.7k, `intern_locked` 22.5k of 366k instructions.

Build-only upper bound: a throwaway build skipped every non-LC_CTYPE item table at intern, with all checks kept.
It was synced and built but never committed. Fault maps, 3 runs each:
* archive 9 -> 8;
* perm functions 4 -> 2 (bash 5 -> 3);
* all anon faults: ls -0.7, sed -1.7, bash -1.0. The freed perm pages are touched later by other allocations.

That is about -2 per en start at best, under the 3-fault bar, so lazy per-category tables are not built (#12928
point 2). The upper bound saved about 15k instructions per en start but no fault.

The check pages (#12928 point 3): `Table3::parse` reads each table's own header words, which sit in the table body,
not in the category header (shift1 +0, bound +4, shift2 +8, mask2 +12, mask3 +16). It checks shifts < 32 and that
the level-1 array fits in the item. The offsets and lengths in the category header cannot answer that at the same
strength, so the checks stay where they are.

The first prototype, which also skipped the checks, was refused by the permission classifier (see the report). It
was not run in any other form.

## What landed here (catalog.rs follow-ups, #12928 point 4)

* `intl::Host::load_text` (alias file): read once into its NUL-terminated copy, never mapped, no probe read.
  `Host::load` (catalogs, catopen): mmap, last byte read through the mapping. Unterminated: unmap and copy, as before
  the -2 change. `crates/legacy/src/intl.rs` is outside the brief's Touches list: the trait needed the second entry.
* Guard: `s07_locale_clauses::catalog_images_touch_each_file_page_once` (selftest counters `FILE_MAPS`, `READS`).
  Plants in `handoff/LOCALE-LAZY-CTYPE-plants.txt`.
* Reading the last byte through the mapping is what the code did before the -2 change. A file truncated between
  fstat and that read raises SIGBUS. Every later read of a mapped catalog has the same exposure, so this adds no new
  one, but it is a trust-boundary item for the threat-model story.

## Layout pass (leg 2, developer flow section 9)

Text faults are counted per 64 KiB window: kernel fault-around maps the whole window on the first fault. The
libc text windows of a bash en start come from exact fault maps (`textpages.py` in the scratch dir):

| build | bash en libc text windows | maps |
|---|---|---|
| base `ab744a128` | 20 | 10 of 10 |
| leg-1 head (`open_image` taking a fn pointer, plus `text_of`) | 22 | 5 of 5 |
| this head (one `open_image(path, text)`) | 21 | 3 + 5 of 8 |

* Cause: the leg-1 split repartitioned `niji_boundary`'s 16 codegen units. These are named by size rank, so the
  archive member order and all text past the hot group were reordered. Two functions bash calls that are outside
  the hot group, `__gettimeofday` and snprintf's `render_simple<ToBuffer>`, each took a window of their own.
* Hot group: bins 0-7 are byte-identical to the base. Bin 8 (rebind mode, the catalog code) is about 250 B
  smaller: `open_image` is 1218 B against the base's `Host::load` at 1274 B, and its callers are 197 B smaller.
  So the change's own code fits.
* The remaining +1 is `render_simple<ToBuffer>` (8.6 KB): 0x37f9c0-0x381b4c straddles the window boundary at
  0x380000. In the base it sat at 0x326e40, inside one window. No traced mode calls snprintf without floats, so
  its position is whatever the link order gives. Any size change in `niji_boundary` moves it, so a further code
  variant here would only be a lottery ticket. Systemic fix (not this story's Touches): a traced probe that calls
  integer snprintf, plus gettimeofday, geteuid and ttyname, so that bash-like shell starts are in the hot group.

## Final-head results (head code = `f26346469`: `63ec5d845` plus line wrapping; its libc.so.6 `.text` is byte-identical to the counted build; later commits change handoff files only)

* Counts `locale-lazy-ctype-counts-3` (shiki, medians of 7, faults / user instructions). The base is
  `ab744a128`'s products; the head is this code's products:

| | ls C | ls en | sed C | sed en | bash C | bash en |
|---|---|---|---|---|---|---|
| base | 124 / 541301 | 142 / 630580 | 130 / 707317 | 146 / 779066 | 124 / 610408 | 142 / 694175 |
| head | 120 / 541109 | 141 / 630389 | 126 / 707040 | 144 / 778840 | 125 / 610298 | 144 / 694051 |
| glibc | 80 / 350737 | 90 / 504330 | 83 / 490350 | 94 / 655702 | 98 / 411922 | 110 / 574127 |

  Instructions are below base on all six rows. Fault totals are within the +-4 run-to-run band. The exact map for
  bash en is +1 libc text window (above).
* Gate `locale-lazy-ctype-gate-4` (`locale-lazy-ctype-gate-3` was green on `63ec5d845`, before the wrap): the direct tier, then `NIJI_FULL_PROFILE=1 cargo xtask so` and
  `hot_text_products` (section 9). The layout contracts of `cargo xtask test`'s products step are checked by
  `cargo xtask so`. The full `cargo xtask test` run is FULL, which is the train's. Plants: `locale-lazy-ctype-plants-4` (`-plants-3` caught 2 of 2 before the wrap).
  The alias plant now mutates `open_image(path, true)`.

## Exact next step

Ruling on the bash en +1 libc text window (recommendation: land; fix it forward with the traced-probe coverage
above). Laziness is closed at under 3 faults (#12928). A further en-start gain needs a different route, such as
fewer archive pages per name lookup.
