# NEXTEST-TAIL-SHARD handoff

Branch `task/nextest-tail-shard` (from `origin/next` 419a9314d). Head: see the report json.

## What changed

- `crates/core/tests/iconv_codespace_products.rs` and `crates/core/tests/oracle/iconv_codespace.c`: the test is
  five shards (`..._shard_0`..`_4`). The oracle takes `-s i/K` (sequences whose first byte is i mod K, blocks of
  256 code points likewise). Shard 0 is the six two-byte charsets (about 6 s); shards 1-4 are GB18030's parts
  0-3 of 4. The per-charset oracle times measured on mei showed GB18030 at 75 s for the reference's run alone, with
  the other six under 0.6 s each, so one shard per charset (the first commit) gained nothing; the second commit
  replaces it.
  Coverage: `assert_cover` (every charset of `CHARSETS` as parts 0..K of one K, each once, nothing else) and
  `assert_part` (the reference output of part i/K has exactly the first bytes and the BT blocks equal to i mod K,
  every one of them), in every shard. Before: 7 charsets, whole. After: the six whole plus GB18030's parts
  0,1,2,3 of 4. Over the parts every first byte 0..255 and block 0..0x10FF is covered once. The assertions per line
  are unchanged.
- `crates/locale/tests/reference.rs`: `generated_sources_carry_the_probed_name_address_and_telephone` runs as 4
  shards over `NAT_LOCALES` (15 locales; ranges 0..4, 4..8, 8..12, 12..15), and
  `generated_sources_take_the_reference_values_and_its_ctype_differences` as 4 shards over `VALUES_LOCALES` (13;
  0..4, 4..7, 7..10, 10..13). Each shard asserts the ranges cut 0..len exactly once (`assert_cover`) and that the
  shard count equals the number of shard tests. The locale lists are the same items in the same order as before.
- `.config/nextest.toml`: the new shards, `collate_root::generated_root_collation_is_the_references_en_us`,
  `network_headers_pass_header_check` and `header_check_cache_follows_its_inputs` join the priority-90 override.

## Not split, and why

- Root collation (72-75 s here): one localedef compile of the DUCET root, then one sort and walk over every code
  point. A shard would repeat the compile and sort; the share of each was not measured. Next step if it becomes the
  wall: time compile, key/sort and walk separately; split the walk only if the walk dominates.
- `network_headers_pass_header_check`: one `header_check.py` run that already uses every CPU it may (its own
  `--jobs`). Splitting it would mean a shard option in the shared header generator (slice contract). Priority only.
- `header_check_cache_follows_its_inputs`: a sequence of phases (uncached/cold/warm, self-test, form probe). These
  could become 3 tests. Not timed per phase in this run; priority only.
- `heap_threads statistics_never_read_below_the_blocks_live_throughout`: one process has to see the whole heap
  state throughout the sampling. It already has priority 90. In the interposed run it is the only test, so priority
  cannot help there. Left alone.

## Measurements (mei, Skylake-SP, 48 threads; same test set; `cargo nextest run` of the iconv + reference binaries)

The nextest `Summary` for the targeted set: before 159.5 s (one run, load about 10-30). After (job after-1): 90.3 / 91.8 / 91.9 s;
after on the final tree (job after-2): 90.1 / 89.7 / 90.6 s (iconv shards max 41.7 / 41.2 / 42.1 s).
(median 91.8 s, three runs, load 76-88).
Longest tests before: iconv 159.5, NAT 117.6, values 101.3, collate 71.5.
Longest after (3 runs): iconv shards max 43.5/40.8/43.5; NAT shards max 34.4/32.6/33.3; values shards max
31.5/32.3/32.2; collate 74.8/72.9/73.5 (unchanged code). The test-seconds go up: iconv 160 to about 172, NAT 118
to about 125, values 101 to about 105, because each shard rebuilds its oracle or the generated sources.
NOT measured: the whole-workspace nextest run (3+3 runs of the full gate did not fit the budget). Only one before run
was made, because the role then held the new tree.

## Exact next step

Jobs: gate-3 green (13 suites, 846 tests). gate-1 was red on clippy arithmetic_side_effects (fixed). gate-2 failed only because my own after-2 job rebuilt the products in the role while gate-2 tested them. plants-1: 8/8 CAUGHT on the tree before the lint fix; plants-3 (pending at hand-back; plants-2 was lost from the queue): the final tree. Nothing left for this story once the jobs are green. A follow-up could time the collation phases and the header_check cache
test's phases.
