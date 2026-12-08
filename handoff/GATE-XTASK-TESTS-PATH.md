# GATE-XTASK-TESTS-PATH handoff (shift 4: hand-back)

Branch task/gate-xtask-tests-path. Role keke:~/w/n3. Decision D-X.192 (records/decisions/D-X/D-X.192.toml).

## What the story did
Measured first (decision rule: cut the biggest part of the step, build or run, without losing what a test proves):
the warm gate's "xtask tests that run no products" step was all running (build 0.1 s); the whole header_check.py
inside s12 `network_headers_pass_header_check` was its largest test (375 s), then s19's attribute probes (189/166 s).
Cut: spec/tools/unit_cache.py, a content-keyed result cache for header_check.py's gcc/g++ -fsyntax-only runs
(store target/header-check-cache/; off with --no-cache, NIJI_HEADER_CHECK_CACHE=0, NIJI_TRAIN=1). New s12 test
`header_check_cache_follows_its_inputs` (uncached/cold/warm header_check on P5 stdio/string units with a shadowing
<stdarg.h>, then `unit_cache.py --self-test`). No test deleted or weakened; the selection is unchanged.

## Before / after (LDCONFIG-QUIET replay at 87b02b5ea, warm, 6 CPUs pinned, keke; logs ~/logs/gxtp-before2.log,
## ~/logs/gate-xtask-tests-path-after2.log, -after.log, -try6.log)
| row | before | after |
|---|---|---|
| affected gate, warm (steady) | 767.8 / 766.3 s | 663.2 / 661.5 s |
| "xtask tests that run no products" | 704.8 / 703.7 s | 599.2 / 597.6 s |
| xtask unit binary alone | 534.3 s | 370.2 s (store cold: 591.7 s) |
| s12 network_headers_pass_header_check | 375 s | 271 s (store cold: 489 s) |
| new s12 cache test | - | 70 s (beside the others) |
| build-unit-after-touch / xtask bin after touch | 126.1 / 98.1 s | 127.0 / 103.9 s (no compile input changed but s12.rs) |
| header_check.py alone uncached / cold store / warm | 369.1 s | 453.9 s / 233.4 s (try6, current code) |
Cold gate not re-run: the change touches no compile input but one test module (build rows above are the proxy).
The first after job's gates were void: the replay copy reused replay-before's target/, whose remez binary carries
replay-before's CARGO_MANIFEST_DIR (remez-check red); after2 rebuilt remez first. gate-warm-a (1790 s) included
that rebuild and an uncached remez-check. Other jobs (this story's gate/plants/full, other stories) shared keke.

## Jobs on the final code (keke)
gate-xtask-tests-path-gate rc 0 (1665 s, 4 cores); gate-xtask-tests-path-plants 10/10 CAUGHT
(handoff/GATE-XTASK-TESTS-PATH-plants.txt holds the results); gate-xtask-tests-path-full rc 0 (full tier, 5297 s, as the brief asks).

## Open
- RULING: the cache stays off under NIJI_TRAIN=1 (the train runs every compiler). Recommend keep off.
- Cost: when every unit misses (first gate on a role, compiler change, a header nearly every unit includes),
  header_check pays +23% (store writing). Warm gates gain more than that, and warm gates are the common case.
- next: form.py's -c/nm/readelf probes (16k uncacheable runs) need an object cache; s19 attr_probe's independent
  compiles could run in parallel; owed #170 (xtask test binary build 126 s) is untouched by this story.
