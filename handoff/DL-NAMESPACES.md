# DL-NAMESPACES (DL-22): handoff

Branch `task/dl-namespaces`; leg 1 design (a0d82455b), leg 2 WIP code (d4dac5c12), leg 3 finished the
slice: dlmopen exported and tested. Role keke:~/w/r5.

## State at the end of leg 3

- Code: dlmopen@GLIBC_2.34 and @GLIBC_2.3.4 (compat-gen: `dlmopen` left `DEFERRED` in xtask/src/compat.rs).
  The loader finds the shared C library by `__niji_thread_walk` at `NIJI_PRIVATE` (`libc_of`, cold, run by
  the first load into a namespace other than 0), not by soname; `Loader::shared` stays the one place;
  `link_in_space` orders the shared tail by that index (C library, then ld.so).
- Test: crates/ld/tests/dlopen.rs `s27_1_c_2_dlmopen_namespaces` (one C program; the reference passes it
  too with argv "own": run on keke by a scratch script, rc 0, gdb listing 3 copies). Covers N-1, N-2, N-3
  (dladdr, _dl_find_object, libgcc `_Unwind_Backtrace`), N-5 id reuse, N-6, N-7 (binding to the root), N-9 r_next, N-11, the
  ruling's shared C library (same malloc and errno; list tail check 55), gdb `info sharedlibrary`.
- Records: differences fragments (shared C library, no compat option; no namespace cap COMPAT-49;
  dl_iterate_phdr lists every namespace COMPAT-50), records/compat/COMPAT-49/50.toml (registered),
  D-27.110 updated, release notes DL-NAMESPACES.md (changes) and -2.md (known limitation), README and
  architecture limitation lines, spec-symbol-gaps.tsv row removed, design §11a "as built".
- Plants: handoff/DL-NAMESPACES-plants.txt (9 plants).

## Jobs (keke)

- dl-namespaces-plants-2: the 9 plants on the final head.
- SUPERSEDED also: dl-namespaces-plants-1 (0790ea4a8: 8 caught, ns-local-scope survived; checks 16-18, probe N-7, added).
- dl-namespaces-gate-4: direct gate + §9 start-up checks (`cargo xtask test`, full-profile
  hot_text_products) on the final head.
- SUPERSEDED: dl-namespaces-gate-3 (stopped by me minutes after its start to gate the final head);
  dl-namespaces-t1/t2 (diagnostic: libniji `backtrace` stops at a dlopened library, see below);
  so-2 (compat alias missing before compat-gen). Earlier legs: gate-1, gate-2.

## Open / not done

- RULING NEEDED: `dl_iterate_phdr` lists every namespace (difference + COMPAT-50 registered); per-caller
  listing needs a dl.S entry passing the caller's address, as dlopen's does.
- Open (leg 2 item 5): `dlopen(RTLD_GLOBAL)` from code in a namespace other than 0 is refused
  `invalid mode`; the reference was probed only for dlmopen. A probe item N-12 would decide.
- Not built: N-8 TLS module ids across namespaces are not tested here (one id space by construction).
- INFORMATIONAL: libniji's `backtrace` unwinds through the program and the C library only (D-2.7), so a
  trace stops at any dlopened library, namespace or not; the test uses libgcc's unwinder.
- The probe under `NIJI_LDSO` was not run: the probe is built against the reference's C library; the
  test program above is the row-by-row comparison instead.

## Do not redo

Design (§11a), ruling #9393 handling, compat-gen, the reference run of the test program.

## Next step

If the gate or plants are red: read ~/logs/<label>.log on keke, fix, rerun on the new head.
