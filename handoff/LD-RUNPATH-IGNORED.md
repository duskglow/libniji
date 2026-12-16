# LD-RUNPATH-IGNORED handoff

Branch `task/ld-runpath-ignored`, head: see the report json (`handoff/reports/LD-RUNPATH-IGNORED.json`).

## What was found
- The brief's libc.so.6 symptom is the registered difference (D-27.16, D-X.95, ruling #7280, COMPAT-37):
  pinned sonames resolve to `<prefix>/<libdir>` after `LD_LIBRARY_PATH` only. For the products build
  (prefix `/`) that is `/lib/libc.so.6`, the one path in the brief's strace. Flagged (#13020); the
  coordinator withdrew the premise and kept the pin.
- Private (unpinned) libraries: DT_RUNPATH and DT_RPATH, by `$ORIGIN` and by absolute path, with the
  program started by the kernel, resolve as on the reference (keke, products of next 284aa4aa6,
  black box, libc supplied by `LD_LIBRARY_PATH`; stock 2.39 shapes `ok` too). No failure.
  Shapes (b) (snapshot-2026-12-15.3 system root) and (c) (niji6) were not run: no root or niji6
  install on the role host within the budget. They use the same `search::search`; the flavour
  changes only `PREFIX`/`LIBDIR`, which affect the pinned and default steps, not RPATH/RUNPATH.
- `LD_DEBUG=libs`/`all` printed nothing because the loader had no `libs` category (only
  `execstack` and `trust`).
- Why LD-RUNPATH-OWN-DIR's/DL-RUNPATH's tests did not show it: their corpus links libc by path
  (`libc-runpath.so` without DT_SONAME), so no test ever needed `libc.so.6` by soname under a RUNPATH.

## Decisions in force
- D-27.123 (new): `LD_DEBUG=libs` logs every search through `Ctx::libs_log`, set only outside
  secure mode (`search::libs_asked`); line text is libniji's own (`ld.so: libs: ...`). Pinned
  sonames get one explanatory line. `all` includes `libs` (exec_stack test adjusted).

## Tests and plants
- `search_cache.rs::libs_debug_names_lists_and_candidates` (pure order + log, secure gate).
- `runpath_search.rs::kernel_start_lists_serve_private_libraries` (RUNPATH/RPATH x `$ORIGIN`/absolute,
  kernel start, LD_DEBUG=libs and all, other category silent).
- `runpath_search.rs::pinned_soname_search_explains_itself` (RUNPATH/RPATH naming the loader's own
  directory and `$ORIGIN`; never searched for libc.so.6; LD_LIBRARY_PATH serves it).
- Plants: `handoff/LD-RUNPATH-IGNORED-plants.txt`, 8 plants (keke-plants7 on the final head).

## Start-up cost (Zen 1, keke; dynamic empty main, user instructions, hot_text_products)
- base 284aa4aa6: 128867. First version: 128919/128920 (+52). Attribution (variants job): LD_DEBUG
  compare +31, libs writer decided per ctx() +28, search log hook -7. Final: ld_env compares the
  LD_ names only for entries starting with L; the start decides the writer once: 128868 (+1, within
  the +/-1 run-to-run spread seen on identical code).

## Open / next
- None required. If the owner wants the reference's LD_DEBUG line format instead of libniji's, that
  is a new ruling (the text is a diagnostic; no program parses it that we know of).
- Do not redo: the libc.so.6-through-RUNPATH question (ruled #7280, #13020).
