# HEADERS-PAIR-CACHE

Branch task/headers-pair-cache, stacked on task/headers-kernel-pair-parity (not landed; synced with
`--base origin/task/headers-kernel-pair-parity`). Code head 7731e8e9b (later commits touch handoff/ only). Role keke:~/w/r4.
Decision D-X.268 (records/decisions/D-X/D-X.268.toml).

## Premise (challenge #12109, accepted by the coordinator)
- The pair verdicts were already cached: a warm alias-matrix module ran 0 compiles (18,924 unit_cache hits) and still took
  99.6 s (6 CPUs). Serial profile (93 s): pair derivation (1,117 `-E -dD` + parsing) 48 s, per-unit hit overhead 29 s,
  the matrix 12 s. Python is GIL-bound, so threads barely help.
- The brief's key (both headers preprocessed alone) is unsound: a pair reaches branches neither header reaches alone.
  The test plants exactly that (libc-compat.h `&& 1/0`, same line count).

## What changed
- `unit_cache.memo(key, trees, compute, compilers, files)`: a value in the existing store, same rules (off with
  --no-cache / NIJI_HEADER_CHECK_CACHE=0 / NIJI_TRAIN=1, expiry, variants). It is keyed on the key, the compiler identity
  and the gcc environment, the code files' content, and every name and content under the trees. It is stored only if the
  trees are unchanged across compute(). `Store.contents` walks the trees (links followed, loops walked once).
- alias_matrix.pair_sweep memos (units, libniji verdicts) over [libc-include, gcc include, kernel-uapi]. Units libniji
  fails always recompile, with the reference. `pairs` mode gains `--work` (an existing kernel-uapi/ there is used) and
  the cache (summary on stderr).
- Tests: unit_cache --self-test memo steps (a change in either tree misses, put back hits, a file added misses), and s12
  `uapi_pair_sweep_store_follows_both_trees` (copies of libc-include and the kernel trees; uncached = cold = warm; the
  libc-compat.h plant and a `<net/if.h>` macro that breaks `<linux/if.h>` each miss and FAIL as an uncached run does,
  also when served again; put back, they hit).

## Numbers (keke, 6-CPU slot, alias-matrix module alone via header_check.py --only, one run each)
| | before (ca9deaad6) | after (7731e8e9b) |
|---|---|---|
| cold | 186.5 s | 207.0 s (host load not controlled) |
| warm | 99.6 s | 41.5 s (warm2 41.3 s) |
| one header changed (string.h comment) | not measured | 116.7 s (1,094 units recompiled) |
Lists identical across cold, warm and one-change runs. Bar (warm at or below ~15 s) NOT met. The remaining warm cost
is the matrix's 6,169 per-unit hits (31 s Python CPU in the module) plus header_check overhead.
Logs: ~/logs/headers-pair-cache-{before,prof,after2}.log on keke.

## Next
- To reach ~15 s: memo the matrix cells the same way. Its libniji side has the same three trees; the reference side
  also reads /usr/include, so measure the cost of hashing that tree first. Or make unit_cache hits cheaper (about 5 ms
  of CPU each, first-touch digests).
- Cold +11% was measured once, unchecked: repeat it before/after under equal load if it matters.

## Jobs
headers-pair-cache-gate, headers-pair-cache-plants (keke, head 7731e8e9b). Measurements: headers-pair-cache-before
(baseline tree), -prof, -after (superseded: the first test version failed), -after2.
