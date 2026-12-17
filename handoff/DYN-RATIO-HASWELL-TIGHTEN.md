# DYN-RATIO-HASWELL-TIGHTEN

branch: task/dyn-ratio-haswell-tighten, code head 264ebc110 (later commits: this note and the report only).

Done: the DYN_START_RATIO Haswell-EP row in crates/core/tests/data/hot_text_bounds.tsv, 13655/12492 -> 12262/11302.
Measured on shiki (Haswell-EP, E5-2697 v3), next 5817c19f5, with the test itself:
`cargo xtask affected --run --only niji-products::hot_text_products --repeat 3` (fast), then the same with
NIJI_FULL_PROFILE=1 (release). Every pass identical: fast 12257 (red: more than 10% under 13655), release 11297
(111,078 user instructions; 9.56% under, not red). Margin: measured + 5, the rule of the Zen 1 row.
Jobs: shiki:dyn-ratio-haswell-tighten-counts (the measurement), shiki:dyn-ratio-haswell-tighten-gate (direct gate on 264ebc110).

Decisions in force: no code change; no attribution (the bisect of the three candidates was not run: budget).
The premise read 12233 at f4e137897; next 5817c19f5 reads 12257 (+24): a small rise since, still far under the old row.

Owed: the rows of the other hosts (Zen 1 13467/12278, Skylake-SP 13182/12093, `*` 13969/12803) were not checked:
no train data with these readings was found from the agent host, and they cannot be measured on shiki.
Next step: read the latest train COUNT lines of this test on the Zen 1 and Skylake-SP hosts; tighten any row more
than 10% under in the same way (measured + 5, a history line in its block).
