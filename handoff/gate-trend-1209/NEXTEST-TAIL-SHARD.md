# NEXTEST-TAIL-SHARD: split the long single tests that set the nextest run wall

Id: NEXTEST-TAIL-SHARD
Kind: tooling
Priority: 80
Size: M
Host: -
Model: opus
Effort: high
BUDGET: 60 tool calls / 160k
Premise: GATE-TREND-1209 measured the main nextest run at 487–534 s on quiet trains for about 9,100 test-seconds on
48 threads (ideal ≈190 s). The wall is set by single long tests:
`niji::iconv_codespace_products builtin_codec*` 348–434 s,
`niji-locale::reference generated_sources_carry_the_probed_name_address_and_telephone` 250–290 s,
`generated_root_collation_is_the_reference*` 190–296 s, `generated_sources_take_the_r*` 228–267 s,
`xtask headers::slices::s12::tests::network_headers_pass_header_check` 174–217 s and
`header_check_cache_follows_its_inputs` 122–283 s (new 12-08). On loaded hosts these stretch 1.3–2.6×. The same
applies to `niji-boundary::heap_threads statistics_never_read_below_the_blocks_live_throughout`, which is the entire
interposed-niji-boundary nextest run (37–110 s).

## The change

1. For each test above, read what it loops over (codecs, locales, headers, phases) and split it into K
   deterministic shards (`..._shard_0`..`_shard_{K-1}`, each covering a fixed, disjoint part of the same list, with a
   check that the union of the shards is the whole list). Pick K so that no shard exceeds about 60 s quiet. Keep each
   test's spec-clause comment on every shard.
2. Where splitting is wrong for a test (a single process that must see the whole state), give it an earlier start
   instead (a nextest override or priority, if the pinned nextest supports it; otherwise leave it and say so).
3. Measure on the role host, quiet if possible: nextest run wall (`Summary`) and the 10 longest tests,
   before and after, three runs each. Report the median and range. Keep only the splits that make no measured row
   slower.
4. Plants (cargo xtask plants): for each split test, a plant that breaks one element of the list in the last shard
   must be caught.

## Proof that coverage is unchanged

For each split test, list the items covered before (from the test body) and the union over the shards after; they
must be equal, and the coverage check in each shard asserts it. Test count rises by K−1 per test; assertions are the same.
