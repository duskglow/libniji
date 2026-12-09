# DL-NAMESPACES (DL-22): handoff

Branch `task/dl-namespaces-2` (continues `task/dl-namespaces`); leg 1 design (a0d82455b), leg 2 WIP code
(d4dac5c12), leg 3 finished the slice: dlmopen exported and tested; DL-NAMESPACES-2 merged next and
settled the open items. Role mei:~/w/s1.

## State at the end of DL-NAMESPACES-2

- Merge of origin/next (da67eb3c9): the CI conflict in crates/boundary/src/ld/dlopen.rs resolved.
  `load_set` keeps `Uniq`'s namespace fields and takes next's per-set symbol memo
  (LD-SYMBOL-INDEX-MEMO); `open_locked` answers `linux-vdso.so.1` with the vDSO's handle in namespace 0
  only (probe N-12: any other namespace searches for a file of that name).
- Probe `tools/probe/dl/namespaces` item N-12 (the vDSO's name from other namespaces), row in design 11a.
- Ruling #9432 (in-namespace `dlopen(RTLD_GLOBAL)`): probed; libniji keeps refusing it with
  `invalid mode`, as `dlmopen` refuses `RTLD_GLOBAL` into a namespace other than 0 (design 11a item 2).
- Test `s27_1_c_2_dlmopen_namespaces`: checks 28-29 (vDSO name in namespace 1), 33-35 (the refusal from
  `dlopen` inside namespace 1, nothing loaded). The extended program passes on the reference ("own").
- Plants: handoff/DL-NAMESPACES-2-plants.txt (the nine of leg 3 re-proven on the merged head, plus
  ns-vdso-space and ns-global-refuse).
- Earlier legs (still in force): dlmopen@GLIBC_2.34 and @GLIBC_2.3.4; the shared C library found by
  `__niji_thread_walk` at `NIJI_PRIVATE` (`libc_of`); differences fragments (shared C library; no
  namespace cap COMPAT-49; dl_iterate_phdr lists every namespace COMPAT-50, ruling #9431 accepted);
  D-27.110; release notes DL-NAMESPACES.md and -2.md.

## Jobs (mei)

- dl-namespaces-2-gate-1: direct gate (`cargo xtask affected --run`) plus the full-profile
  `hot_text_products`; `cargo xtask test` is the train's (FULL).
- dl-namespaces-2-plants-2: the eleven plants, all caught.
- SUPERSEDED: dl-namespaces-2-plants-1 (stopped by me at its start: its RAM dir was under /dev/shm, this is a Skylake-SP host).
- Diagnostic: dl-namespaces-2-t1 (check 28 asserted a NOLOAD text libniji does not set, see below),
  dl-namespaces-2-t2 (the namespace test green).

## Open / not done

- INFORMATIONAL (not namespaces): `RTLD_NOLOAD` when no file is found (bare name on no search path, or a
  missing path) gives NULL and no dlerror text in libniji; the reference sets
  `<name>: cannot open shared object file: No such file or directory`. A NOLOAD of an existing file that
  is not loaded gives NULL and no text on both. Check 28 asserts only the NULL. A follow-up story would
  search for the file on a NOLOAD miss to set the text.
- Not built: N-8 TLS module ids across namespaces are not tested here (one id space by construction).
- libniji's `backtrace` stops at any dlopened library (D-2.7); the test uses libgcc's unwinder.

## Do not redo

Design (§11a), ruling #9393 handling, compat-gen, the merge with next, probe N-12, the reference run.

## Next step

If the gate or plants are red: read ~/logs/<label>.log on mei, fix, rerun on the new head.
