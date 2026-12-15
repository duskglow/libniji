# LOCALE-START-FOOTPRINT handoff

* Branch `task/locale-start-footprint`, one commit on next `74fb80045` (LOCALE-FILES-TRUST landed through -8, so the
  stack is next itself). Role keke n1. Scratch and maps: `keke:~/work/LOCALE-START-FOOTPRINT/` (`rec-base/`,
  `rec-head/` from DYN-START-FAULTS's `rec.sh` and `classify.py`; kits `kit-base`, `kit-head`; `wl.sh` workload counts).
* Landed here: `catalog::image_of` reads the last byte with pread. A NUL-terminated file is mapped as before. Any other
  file (the alias file, gencat catalogs) is read with pread into its NUL-terminated anonymous copy, never mapped.
  Per-mapping maps: ls en 99 -> 98 (`locale.alias` page + copy page -> one kernel-written page); perf-stat medians
  move within noise (ls en 98/98, sed 100/99, gawk 144/146, spread 2-4). C unchanged. Workloads unchanged.
* Measured and dropped: checking only the standard ctype tables at load moved no fault (archive stays 9 pages: the
  pages `CtypeFile::parse` reads are the standard tables that `wide()` and the start use anyway). Reverted; the load
  check stays whole. The test now also covers corrupt alnum and tolower headers.
* Probe (black box, substitute alias file under `unshare -r -m`): the reference applies `locale.alias` to canonical
  names too (`en_US.UTF-8`, `C.UTF-8` entries honoured) and opens the file under every non-C locale. Skipping the
  alias file for a canonical name would change behaviour, so it is still read for every name.

## Where the en-minus-C gap is now (ls, base 99/79 = +20, head 98/79 = +19; reference 77/66 = +11)

| en-only cost | faults | what it would take |
|---|---|---|
| locale-archive 9 vs 7 | +2 | `replace` 3, `find_named` 2, `CtypeFile::parse` 3 (standard tables), `intern_locked` 1. Needs the ctype tables read at first wide use, not at load: a D-7.13 / ruling #3348 change (the check runs at load) |
| perm arena (`Glue::value`/`slice`, 16 KiB first chunk) | +3 | the pages are the view and item tables actually written (`memset` fill, `intern_locked`, `copy_avx2`); a smaller chunk saves nothing. Saving needs per-category tables built at first use (D-7.13 says the view is built before the handle is published) |
| alias copy | +1 | read through a stack buffer and keep only the answer (changes the "read once" model in `intl::aliases`) |
| vvar | +1 | gettext's one-second recheck clock (`recheck::now`, CLOCK_MONOTONIC_COARSE through the vdso) on the first lookup: D-7.12 owner ruling; a syscall instead would trade a fault for a syscall |
| libc bss (`intl::translate` 2), text +1, rodata +1 | +4 | gettext state and code |

## Exact next step

Ask for a ruling on a lazy ctype-table and per-category view build (D-7.13, ruling #3348). Only that can reach the +11
bar. The alias stack scan and the clock are worth 1 fault each.

## Leg 2 (LOCALE-START-FOOTPRINT-2, branch `task/locale-start-footprint-2`, role mei s1)

* Scope (coordinator, 12-15): land what leg 1 proved; nothing new. Code is unchanged from `5bc9abc93`.
* The inherited head passed clippy and static. Synced with `--base origin/next` (stack is next at `74fb80045`; next
  since then only touches headers and docs). Gate `locale-start-footprint-2-gate` passed (3071 tests, 0 failed).
  Plants `locale-start-footprint-2-plants` caught 2 of 2 (`handoff/LOCALE-START-FOOTPRINT-2-plants.txt`).
* `locale-start-footprint-base-so` (keke) is SUPERSEDED. It built the merge base on purpose for the before count,
  so it never tested this head. The 99 -> 98 count is carried from leg 1's keke maps (`rec-base`, `rec-final`).
  This leg did not re-measure it.
* `init_short_programs` stays at 358 of 358 on this head. Its check is exact, and its startup-only program never
  reads a catalog or alias file, so this change does not move it.
* Rulings in force: #12914 (lazy ctype tables and per-category views) goes to the backlog as its own design story
  after 12-22, not this chain. #12915: keep the vdso clock read. Skipping the alias file for canonical names
  stays dropped.
* Next step: none in this chain. Land it.
