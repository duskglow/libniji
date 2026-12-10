# PRODUCTS-AREA-BINARIES: products tests into area binaries of `niji-products` (leg 1 of ~5)

Branch `task/products-area-binaries` (from next f05720426). Leg 1 head: see the report json. Decision D-X.218.
Backlog #169, owner ruling #10119 ("net faster"). The measured basis is PRODUCTS-ONE-BINARY -1/-2 (do not redo).

## Decisions in force

* Package `niji-products` (`crates/products`, test-only, empty lib with `#![forbid(unsafe_code)]`), no
  `[profile.dev.package]` entry, so opt-level 0; its deps niji / niji-boundary / niji-math stay at 2.
* Area = `crates/products/tests/<area>/main.rs` + one file per former `*_products` target (module of the same name,
  content unchanged but for `#[path]` support paths `../../../core/tests/support/...`).
* Logical identity stays `(crate, target)`: a moved set is `(niji-products, <module>)`. `xtask/src/products_area.rs`
  (`AREAS` table, checked against the tree by `areas_match_the_tree`) maps it: `locate`, `nextest_term`
  (`(binary_id(niji-products::<area>) & test(/^<module>::/))`), `cargo_selection` (`--test <area>` once + modules to
  keep), `set_of_test` (failed test back to its module).
* `affected`: discovery makes one Target per module; a module file selects only its module, the area's `main.rs` all
  of its modules, a non-Rust file of another crate's `tests/` the targets whose own text names its full path
  (`build_pair("crates/core/tests/oracle/x.c")`); steps run `-p niji-products --test <area> -E 'test(/^m::/)'`
  (`with_modules`; `cargo test` fallback: `-- m::`); `FailedId::parse` maps area test names.
* `nextest::products_once_term` covers `package(niji-products)` (first pass only, as every `_products` target).
* `skip_note` names the module (`test_set(module_path!())`), not the area executable.

## Leg 1 (done): the `text` area, 20 modules, ~2.2k lines

argp, diag, env_contract, getopt, iconv, iconv_charmaps, iconv_listing, langpack, locale, monetary, printf,
printf_corpus, regex_corpus, registry, scanf, stdio, timefmt, versions, wstream, zones. None of them is in a
nextest.toml group, PASS2_PRODUCTS, LAYOUT_TESTS or longsweeps, and none uses `CARGO_CRATE_NAME`.

Counts (job `products-area-binaries-counts`, keke r5, `cargo test --no-run -p niji -p niji-math -p niji-boundary -p
niji-products --timings`, unit durations of the products test units; the host also ran this story's gate and plants,
so absolute numbers are loaded-host numbers like the before table's):

| scenario | before (PRODUCTS-ONE-BINARY, 73 targets) | after leg 1 (54 targets) |
|---|---|---|
| cold, products units | 331 unit-s | 259 unit-s (text area 5.1) |
| one product file touched (getopt) | 1.3 unit-s, 1.9 s wall | 3.9 / 3.8 unit-s, 4.4 s wall |
| `support/oracle.rs` touched | 272 unit-s, 62 units | 203 unit-s, 43 units (text area 5.0) |
| `crates/core/src/lib.rs` touched | 335 unit-s, 73 units (454 s wall) | 287 unit-s, 54 units (447 s wall) |
| products test binaries | 73 | 54 |

Slower: a one-file edit in the text area, +2.5 s (unit) / +2.5 s (wall). Faster: every helper and library change
(-69 and -48 unit-s at this leg; the 20 moved units cost ~4.6 unit-s each at opt-level 2, the area 5-8 s).

Gate: `products-area-binaries-gate-3` (keke r5, direct tier, head 5bfe7e501): rc 0; `test -p niji-products
(products targets)` 129.9 s, all 20 modules ran (23 passed, 2 skipped by their own tool checks). The tier escalates
Cargo.toml / Cargo.lock / xtask files to the train's FULL (bounded set here). Plants: `products-area-binaries-plants-4`
13 of 14 caught; area-root-none survived (with one area the unknown-file fallback selects the same set), the test now
checks the rule's reason, and `products-area-binaries-plants-5` caught it on the final head.

## Open questions

* RULING NEEDED (owner/coordinator, cheap): the `text` area has 20 modules / 2.2k lines and its one-file edit costs
  3.9 s; -2's table says ~1.2 s per 1000 lines, so 1.5k-line areas would give ~2.5 s at one more link each.
  Recommendation: keep ~2.5k-line areas as briefed (the net is what the ruling asks for).
* `test_uses_products(krate, "text")` (plants' judge of `cargo test -p niji-products --test text`) finds no target
  by an area name, so it answers "may use products" (conservative: the plants tool rebuilds the products). Route it
  through `products_area` in leg 2 (`modules_of(area)`, any module `products`).

## Next legs (one area each; keep next green at every push)

2. `math` (12 niji-math files, 2.7k lines): replace `env!("CARGO_CRATE_NAME")` (verdict keys, `shard.rs`
   `shards_of`, oracle_values names) by the module name (`module_path!()`'s `_products` component, as skip_note
   does); rewrite nextest.toml's priority and `threads-required` entries to `binary_id(niji-products::math) &
   test(/^special_ld_products::.../)`; `affected::test_group_binaries` must then read `binary_id(..)` terms;
   `longsweeps.rs` path; `pool_matches_the_nextest_config`; `CARGO_MANIFEST_DIR/tests/<file>.rs` -> module paths.
3. `system` (the nextest `privileged` group: admin, aio, catalogs, dns, fstree, mntent, netdb, noproc, nscache,
   patterns, posixipc, process, syslog, terminals, users; ~3.5k lines, maybe two areas): the group filter becomes
   `binary_id(niji-products::system)`; noproc's `crate::scratch` path (PRODUCTS-ONE-BINARY note) needs a module
   scratch.
4. `image` (hot_text, heap_meta, cold_bss, iconv_reloc, tool_symtab, mallocdbg): PASS2_PRODUCTS and LAYOUT_TESTS
   keys become `(niji-products, m)` (`nextest_term` already maps PASS2 terms); tools/hottext, validation/wl_lock*.
5. `runtime` (crt, cxx_throw, forced_unwind, backtrace, gmon, thread_db, libmvec, sonames, deb_symbols,
   legacy_default, timers, gai_*, hostconf_*, digits_dots, netaddr, ns_parse, iconv_codespace, failinject) and the
   final before/after table on next with the warm gate wall time (brief step 3).

## Do not redo

PRODUCTS-ONE-BINARY's before table and area-size table. The counts script is `counts.sh` in the scratch directory
(copied to keke `~/w/r5-counts.sh`); its unit-second parse is the one-liner over `cargo-timings/*.html` recorded in
the report.
