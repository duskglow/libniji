# LOADER-CACHE-SONAME (TF-4) handoff

Branch task/loader-cache-soname, stacked on origin/task/loader-files-trust-4 (sync with `--base origin/task/loader-files-trust-4`;
role shiki:~/w/sh5; job labels must start `loader-cache-soname-`).

## Done (pushed)
- Guard: `niji_ld::search::Via`, `Kind::Library`, `Reason::Soname`, `soname_binds`, `library_refused` (crates/trust),
  image.rs `Bind`/`open_start`/`open_candidate`, dlopen.rs `candidate`, trusted.rs `report_binding`.
- Differences row (no compat flag) and decision record D-X.253 (records/decisions/D-X/D-X.253.toml; its tests list
  cache_binding.rs::cache_binds_only_the_named_object and trust.rs::soname_binding).
- Integration test crates/ld/tests/cache_binding.rs PASSES on shiki (job loader-cache-soname-test4): swapped entries
  (links named by the key to the other object) bind nothing, one report each, exit 127; honest cache resolves;
  dev-link, no-soname and plain entries resolve with no report. Bind-mounted cache in `unshare -r -m`; cache files must be 0644.

## Findings
- The cache answers a lookup with ONE entry; a skipped entry sends the search to the next step (default dirs), not to
  the cache's next same-key entry. Test says so. Brief's "continue the search" read that way.
- `LD_DEBUG=trust` prints "debug option `trust' unknown" warnings (several) from the loader's debug-option parser though
  the trust reports work: INFORMATIONAL, someone should teach that parser the `trust` category (not this story).
- Secure half (AT_SECURE refuses 0775 library from cache and from a default dir, ruling #12478) has NO end-to-end test:
  a setgid start needs a mapped supplementary group, which the userns that can bind-mount a cache cannot give, and a
  default dir cannot be made writable. Only the pure rule `library_refused` is unit tested. Report as a gap/ruling item
  (options: a test-only env hook, or a sudo harness: sudo was refused here, not worked around).

## Not done
1. Plants via `cargo xtask plants` (docs/plants.md format `id | path | pattern | cmd | msg:`): soname compare
   (crates/trust/src/trust.rs soname_binds: drop the '.' rule, drop None rule, equal check), `Bind::binds` bypass
   in image.rs, `refuses_mode` and `library_refused` mutations (caught by trust unit tests), the Via tag, the report.
   Cmd for loader plants: `cargo test -p niji-ld --test cache_binding` (needs `cargo xtask so` products; use xtask
   affected --only form if plain test cannot rebuild products).
2. `cargo xtask static`, clippy, `cargo xtask precheck`, affected gate (`jobrun loader-cache-soname-gate`).
   xtask/src/trust_open.tsv may need rows.
3. Start-up counts vs origin/next release products (no added syscall expected; one compare per cache hit).
4. Check the `Via` tagging of `PREFIX != "/"` default dir and pinned names (Listed) is intended.
5. handoff/reports/LOADER-CACHE-SONAME.json update with jobs, then `ops handback-check`.

## Leg 3 result
11 plants CAUGHT (plants3), gate2 green, static and clippy clean. Not done: start-up counts vs origin/next (no added syscall), secure end-to-end test (gap, see report). Branch not rebased onto moved base 87a86e10f.
