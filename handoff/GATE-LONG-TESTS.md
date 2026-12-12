# GATE-LONG-TESTS: split the tests that bound the gate, start the longest first

Branch `task/gate-long-tests`. The head is in the report (`handoff/reports/GATE-LONG-TESTS.json`). Decision: D-X.258.

Continued in `handoff/GATE-LONG-TESTS-2.md` (review CR-GATE-LONG-TESTS-R1): the coverage test is now a self-test (19.5 s alone, not 164.7) and the form module is pinned to part 4; lines below about the coverage test are superseded.

## What changed

| old test (CI pass 1 s / alone s) | now | split by |
|---|---|---|
| xtask `network_headers_pass_header_check` (516 / 320) | `network_headers_pass_header_check_shard_0..5`, `network_headers_pass_h2ph_and_the_hosts_macros`, `header_check_shards_cover_the_whole_run` | `header_check.py --shard K/N` (new): the K-th of every N units in a whole run's order, and of every N slice modules' `problems`; the slice table's problems in part 0 |
| xtask `header_check_cache_follows_its_inputs` (322 / 112) | the same name (cached runs), `unit_cache_self_test_passes`, `header_check_cache_follows_the_form_probes_inputs` | its three independent parts, each on its own copy of libc-include/ |
| locale `collate_root::generated_root_collation_is_the_references_en_us` (396 / 106) | `..._en_us_shard_0..2` | 3 stretches of the adjacent pairs, the corpus in part 0 |
| boundary `sym_getpass_bound` (307 / 54) | `sym_getpass_bound` (4 MiB line), `_without_memory`, `_set_on_a_pipe`, `_set_on_a_terminal` | one test per probe child |
| locale `generated_charmaps_compile_like_the_reference` (256 / 71) | `..._en_us_utf_8`, `_de_de_utf_8`, `_fr_fr_utf_8`, `_ja_jp_utf_8`, `_tr_tr_utf_8`, `_en_us_iso_8859_1` | one test per locale and charmap |
| locale `generated_sources_keep_the_reference_ctype_numbers_and_root_order` (251 / 82) | `..._en_us`, `_de_de`, `_fr_fr`, `_ja_jp`, `_tr_tr` | one test per locale |
| locale `generated_legacy_codesets_hold_...` (221 / 72), products `init_prefixed_interpreter_trace_...` (281 / 131), `deb_manifest coexist_packages_are_the_manifest` (273 / 111) | unchanged, priority 95 | not split (below) |

Asserts, old against new: each old assertion is now made by exactly one of the new tests. The header check's whole run is
the union of the 6 parts. The coverage test checks this on a selection of units and modules for the 6 parts the tests run, so a part
cannot lose or repeat units without failing. The cache test's assertions are unchanged, cut at the part boundaries. The
self-test and form parts used the cache test's include copy once `<stdarg.h>` was removed again, which is a plain copy;
each part now makes its own. getpass, charmaps and ctype assert the same per case. In the collation test, the pairs
loop sees every adjacent pair once over the three parts (stretch boundaries overlap by one code point), and the corpus
check runs in part 0.

Not split:
- legacy codesets already compiles its entries on up to 16 threads, so a split saves no CPU.
- init trace (131 s alone) and deb coexist (111 s alone; two package builds, and the mixed-set check needs both) are
  under 300 s in CI.
- All three are now priority 95.

Order: `.config/nextest.toml` adds a priority-95 override, after the privileged chain (100) and before the other long
tests (90). It covers the parts above, the three unsplit tests and the 4 iconv codespace shards (192-199 s). The CI log
showed the tier-90 tests (iconv shards, header tests) starting ~100 s after the first wave. Unlisted long tests
(init 281, charmaps 256, ctype 251, legacy 221) started at ~540-570 s of an 824 s pass.

## Measured (alone, shiki 12-CPU pin, NIJI_TRAIN=1, `--test-threads 1`)

Before: `gate-long-tests-before` (baseline on origin/next e7228f225). After: `gate-long-tests-after` (head 5e1201fc1).
The pass-1 wall in CI is owed to CI: before = the last 3 green CI gates on next, after = the first 3 with this change.

| old test | before s | after s (each new test) |
|---|---|---|
| network_headers_pass_header_check | 320.1 | shards 36.1 / 114.9 / 36.5 / 43.0 / 99.8 / 49.3 (sum 379.6: ~10 s set-up per part); h2ph+s12 0.6; coverage test 164.7 at N = 1-4,6 (cut to N = 6 after this run: 7 instead of 16 runs, ~72 s estimated) |
| header_check_cache_follows_its_inputs | 112.0 | 29.3 / self-test 1.4 / form 72.1 |
| collation en_US | 106.0 | 85.7 (corpus and set-up) / 22.5 / 28.9 |
| sym_getpass_bound | 54.2 | 5.1 / without_memory 55.3 / pipe 0.0 / terminal 0.1 (no gain: the 64 MiB no-memory child is the whole cost) |
| charmaps | 71.3 | 12.4 / 12.9 / 13.0 / 10.6 / 12.5 / 7.6 |
| ctype | 82.0 | 15.8 / 15.6 / 15.6 / 14.5 / 15.5 |
| legacy, init trace, deb coexist (unchanged) | 71.5 / 130.7 / 111.2 | 48.1 / 4.8 / 127.1 (run-to-run state: init's 131 s before included work its warm run skipped) |

Longest single test alone: 320 s before, 127 s after (deb coexist, unchanged); the longest split part is 115 s. Under CI's
contention the CI times were 1.6-5.7x the alone times (e.g. getpass 307 vs 54). 300 s in CI is therefore an estimate,
owed with the CI runs. Cost: the header check's parts total ~60 s more CPU than the whole run (set-up per part), plus
the coverage test.

## Open / next

- Check that the order holds in the first CI pass 1 log after landing: SLOW lines of the priority-95 tests come first.
- header_check's slowest single slice modules (form ~99 s, s13.d/d0 ~96 s alone) now bound the header shards. The
  next lever is inside those modules (their compiles are serial), not more shards.
