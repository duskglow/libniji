# LOADER-CACHE-SONAME (TF-4) handoff

Branch task/loader-cache-soname, stacked on origin/task/loader-files-trust-4 (sync with `--base` that).

## Done (pushed, compiles on shiki:~/w/sh5, niji-trust unit tests and ld search_cache pass)
- `niji_ld::search::Via {Listed, Cache, Default}`: the search callback is now `FnMut(&mut PathBuf, Via) -> bool`
  (callers: link.rs start + trusted_search, dlopen.rs find/candidate, trace.rs, dlsym.rs; test search_cache.rs).
- crates/trust: `Kind::Library`, `Reason::Soname`, pure `soname_binds(name, soname)` and `library_refused(secure, searched, mode)`
  with unit tests.
- image.rs: `Bind {via, name}`; `open_start` / `open_candidate` wrap `_in` fns: mode check right after the existing
  fstat (secure + Cache/Default + g/o-writable -> skip, report Writable), soname check after parse for Via::Cache
  (Mapped: checked.dynm; View: `trusted::soname_of_view`) -> release, report Soname, `Unusable::Skip`.
- dlopen.rs `candidate` has the same two checks (new `via` param).
- trusted.rs: `report_binding(st, path, reason)` reports kind `library`.
- Differences row docs/differences.d/behaviour/a-library-the-cache-binds-... (no compat flag, R3 and ruling #12478).
  Decision record D-X.253 is NOT yet written ("write it as a record in the first story that needs it": check
  `records/decisions/D-X/` for what LOADER-FILES-TRUST already wrote; the row cites D-X.253).

## Not done
1. Integration test (crates/ld/tests or crates/core/tests, pattern: trust_report.rs / ldso_search.rs): a cache from our
   ldconfig with two entries swapped -> each name binds the right object through the default directories, one report
   each; development-link and no-DT_SONAME entries still resolve via the cache; secure program (AT_SECURE, e.g. setuid
   or the loader's secure test hook) refuses a 0775 library from the cache and from a default directory.
2. Plants via `cargo xtask plants` (docs/plants.md: one per clause: soname compare, dev-link rule, absent soname,
   secure mode check on both paths, Via tagging, report).
3. `cargo xtask static`, clippy, `precheck`, affected gate; xtask/src/trust_open.tsv may need rows if static complains.
4. Start-up counts vs origin/next release products (brief's Cost): expect one compare per cache hit, nothing on the
   measured default start if it takes no cache path; no added system call.
5. Check the `Via` tagging of `PREFIX != "/"` default dir and pinned names (Listed) is intended.

## Next step
Sync (`--base origin/task/loader-files-trust-4`), write the integration test, run precheck, then gate + plants.
