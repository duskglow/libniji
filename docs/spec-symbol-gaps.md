# ABI names that no libniji product defines

This page is generated from `cargo xtask symcov`. `symcov` walks every row of
`spec/abi/versions.tsv` (Appendix C: every library, name and version node of glibc 2.39). The
per-name table is [`spec-symbol-gaps.tsv`](spec-symbol-gaps.tsv) (class, symbol, library, version
class, missing versions, where it is missing, owner, spec section). Regenerate both with
`cargo xtask so && cargo xtask symcov --tsv docs/spec-symbol-gaps.tsv`.

**How it is checked.** A version row is present when the library's `target/niji/*.so*` defines
`name@@version` (default rows; an unversioned definition also counts) or `name@version`
(compatibility rows), by `nm -D --defined-only`. A default name must also be defined by the
library's static archive (`nm --defined-only`); `missing_in` says where it is missing (`so`, `a`,
`so+a`). `libm.a` and the empty `libresolv.a` resolve shared and resolver names from `libc.a`.
Version class: `private` (`GLIBC_PRIVATE` only), `compat` (every missing version is a
compatibility version, so new programs cannot link against it), else `default`.

## Counts

4,523 names (4,818 version rows) in `spec/abi/versions.tsv`; 338 are not directly defined by their target `.so`.

* **0 missing default dynamic symbols** across every library (`libc.so.6`, `libm.so.6`, `libmvec.so.1`, `ld-linux-x86-64.so.2`, `libresolv.so.2`, `libBrokenLocale.so.1`, `libthread_db.so.1`).
* **0 missing public compat symbols** in `libc.so.6`, `libm.so.6`, `libresolv.so.2`, `libnsl.so.1`, and the merged-library placeholders (`libpthread.so.0`, `libdl.so.2`, `librt.so.1`, `libutil.so.1`, `libanl.so.1`).

| Class | Names | What it is | Owner in the plan |
|---|---:|---|---|
| (a) dynamic linking / ld.so / malloc_debug | 52 | `ld-linux-x86-64.so.2` (25 `GLIBC_PRIVATE`, 1 `__rtld_version_placeholder@GLIBC_2.34` version-node anchor with no callers); `libc_malloc_debug.so.0` (26 compat names shared with `libc.so.6`, intentionally forwarded via `DT_NEEDED libc.so.6` per D-27.9 rather than duplicated; `malloc_get_state` and `malloc_set_state` are exported directly) | Phase 14 (closed) |
| (b) compat-only, in a library libniji ships | 0 | none left: all compat symbols in `libc.so.6` (528), `libm.so.6` (147), and `libresolv.so.2` (11) are exported | Phase 15 (closed) |
| (c) library libniji does not replace yet | 0 | none left: `libnsl.so.1` (121 compat stubs, D-29.6), `libBrokenLocale.so.1`, `libthread_db.so.1`, and `libmvec.so.1` are all built | Phase 15 (closed) |
| (d) phases 1-13 default symbols | 0 | none left | Phases 1-13 (closed) |
| (e) legacy tier, default version | 0 | none left | Phase 15 (closed) |
| (m) milestone 5 (libm) | 0 | none left | Track M (closed) |
| (p) GLIBC_PRIVATE | 286 | `libc.so.6` 278, `libnsl.so.1` 6, `libresolv.so.2` 2 (plus 25 in `ld-linux-x86-64.so.2` under class `(a)`, 311 total): glibc-internal interfaces not linkable by programs; libniji uses `NIJI_PRIVATE` for its own inter-library seams | Out of scope |
| **Total** | **338** | | |

## Notes

* `symgap` compares against glibc's installed `libc.a` only; `symcov` covers every library of the ABI table.
* `GLIBC_PRIVATE` names (311 total across `libc.so.6`, `ld-linux-x86-64.so.2`, `libnsl.so.1`, and `libresolv.so.2`) are out of scope: programs cannot link them, and libniji ships its own `NIJI_PRIVATE` inter-library interfaces instead.
* `libc_malloc_debug.so.0` defines `malloc_get_state@GLIBC_2.2.5` and `malloc_set_state@GLIBC_2.2.5` directly and resolves the 26 allocator symbols shared with `libc.so.6` through `DT_NEEDED libc.so.6` (D-27.9).
* `libresolv.so.2` ships both its own code and forwarding entries to `libc.so.6`; `libresolv.a` is an empty archive whose static symbols live in `libc.a` (D-16.6).
