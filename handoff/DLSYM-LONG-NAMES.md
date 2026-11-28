# DLSYM-LONG-NAMES handoff (issue #29), continued by DLSYM-LONG-NAMES-2

Branch `task/dlsym-long-names-2` (code head 2f46615ad; this note and the report on top), continuing `task/dlsym-long-names` with the
commits below. Role keke:~/w/n1. Jobs on 2f46615ad: release5 green, plants4 6 of 6 caught, gate pending at hand-back.

## What changed (DLSYM-LONG-NAMES)
- `crates/boundary/src/ld/io.rs` `c_string`: no 4096-byte cap. It was the cause of #29: dlsym/dlvsym names and
  versions, dlopen file names, env entries (LD_LIBRARY_PATH, LD_PRELOAD), ld.so arguments and AT_EXECFN all went
  through it, so a longer dlsym name was cut and looked up as a different name.
- `crates/boundary/src/dlerr.rs`: the dlerror record grows to fit the text. Header words pending, size, old
  record; text at offset 24. The first record is still 8 KiB. The replaced record stays mapped until the next
  `dlerror` call or thread exit. If the larger mmap fails, the text is cut and still set.
- `crates/boundary/src/ld/dlopen/dlsym.rs` `object_name`: argv[0] and object paths named whole.
- Test `crates/ld/tests/dlsym.rs::s27_1_c_3_dlsym_long_names_any_length`; D-27.99; release note fragment.

## DLSYM-LONG-NAMES-2: the CI red (release WINDOW-BIN-BYTES, mode tool 3 windows > 2)
- Cause, from the release plans of next (f0c1efbf5) and the branch, built on keke (the only start-up section that
  changed): `locale::compat_ctype_objects` 600 -> 1286 bytes. `dlerr::set` had grown past the inline threshold,
  so `niji_dl_sym` stopped inlining there and its six-name loop was unrolled around out-of-line calls
  (127 -> 270 instructions). hot-text.signatures identical on both.
- Fix (code head 2f46615ad): `set` composes a text that fits RECORD into the first RECORD bytes as before; a
  longer one is measured first and set by `set_long` (cold, never inlined) before anything is written (a first
  attempt that composed first overwrote a text `dlerror` had returned: the plants baseline caught it, check 10).
  `c_string` keeps its bounded 4096-byte inline scan, the old 2x-unrolled loop, and returns from inside it; a
  string with no NUL in it goes on in `c_string_rest` (cold, never inlined). `niji_dl_sym`'s static-program
  branch is cold (`dl_sym_static`) and `niji_dl_sym` is `#[inline(never)]`: inlined, the six-name loop in
  `compat_ctype_objects` unrolled to 1127 or 1286 bytes whichever way `set` went (both red); called, 671 (green).
- Results on 2f46615ad (keke): release check (NIJI_FULL_PROFILE=1 so + hot_text_products, job
  dlsym-long-names-2-release5): all 13 layout contracts hold, tool 2/2, hot_text_products 37 passed.
  Release-plan diff vs next: the one start-up section that changed is compat_ctype_objects 600 -> 671 bytes;
  bin totals move by filler only (bin 1 -103, bin 2 +449, bin 3 -265).
- instructions:u per call (release builds, (N=200000 minus N=0)/N, 3 runs identical): found `printf`: next 1662,
  branch 1651, stock 847. Missing short name + dlerror: next 2853, branch 2942 (+89), stock 3333. The +89 is
  the failure text's `dlerr::set` in ld.so, now called out of line (1643 bytes) instead of inlined into the
  dlsym entry, plus the length sum. Fix-forward (not done, no time to gate it): make `set` cheap enough to inline
  again in ld.so (for example `compose` copying whole parts rather than a byte loop) and measure that row.

## Open (unchanged from DLSYM-LONG-NAMES)
- dlopen of a name longer than PATH_MAX: stock's text ends `File name too long`, libniji's `No such file or
  directory`. Both refuse the name. Needs probes of stock's errno rule across candidates first.
- The libgccjit run used libniji's ld.so with `--library-path`, not an installed system flavour.

## Don't redo
- The ELF string-table paths (relocations, lazy binding, VERDEF/VERNEED) never had a cap.
- Base-vs-branch layout comparison: scripts in keke:~/work/DLSYM-LONG-NAMES-2 (layout.sh builds both release
  plans; release.sh is the §9 release check; counts.sh/dlsym_count.c the short-dlsym instruction counts).

## Next step
Land after CI; the coordinator posts the #29 comment (text in the hand-back).
