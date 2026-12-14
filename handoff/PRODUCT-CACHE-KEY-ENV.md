# PRODUCT-CACHE-KEY-ENV

Branch `task/product-cache-key-env`. Code head `d5fb63cdc`; later commits touch handoff/ only. Status: COMPLETE.

## Done (in force)

* `so_cache::NOT_KEY_ENV` (read by `key_env_names`, so by the set key, the trace key and `layout_verdict::host_inputs`'
  `NIJI_*` lines) holds `NIJI_SO_READS` (as before), `NIJI_SO_VIEW`, `NIJI_SO_VIEW_OUTSIDE` (the view's socket) and
  `CARGO_BUILD_JOBS`. `LANG` and `LC_CTYPE` are out of `ENV_EXTRA`. D-X.277 records all of it.
* Where LC_CTYPE came from: python3's C-locale coercion (PEP 538). With LANG unset or `C`, python3 sets
  `LC_CTYPE=C.UTF-8` in its own environment, so every child of `tools/so_view.py` (the gate's products step) had it;
  a plain build did not. Checked on keke: `env -i python3 -c 'print(os.environ.get("LC_CTYPE"))'` prints `C.UTF-8`
  (also with LANG=C; `None` with LANG=en_US.UTF-8).
* Test `a_gate_entry_serves_a_plain_build_at_the_same_tree`: the gate side carries the view, reads switch, job count
  and LC_CTYPE=C.UTF-8; the plain side another LANG and job count; it must hit.
* keke role n1, all on `d5fb63cdc`: precheck `product-cache-key-env-precheck2` GREEN (38 checks); plants
  `product-cache-key-env-plants2` 5/5 CAUGHT; gate `product-cache-key-env-gate2` green (1010 passed, 0 failed);
  hit `product-cache-key-env-hit2`: the gate stored set `2d168ce1...`, then a plain `cargo xtask so` under `~/bin/gate`
  at the same tree: `product cache hit 2d168ce1...`, 1693 products restored, so/total 2.1 s (a full build: ~410 s).

## Byte measurement (jobs `product-cache-key-env-bytes`, `-bytes2`)

Products builds from a clean `target/`, `NIJI_SO_CACHE=0`, only HOME, PATH, SHELL and the variables below; sha256 of
every file under `target/niji` and `target/product` (3187 files):

| build | tree | CARGO_BUILD_JOBS | LANG | LC_CTYPE | so/total | files differing |
|---|---|---|---|---|---|---|
| A | 736dd7e28 | 60 | C | unset | 417.7 s | - |
| B | 736dd7e28 | 6 | C | unset | 414.5 s | 0 / 3187 vs A |
| C | 736dd7e28 | 60 | en_US.UTF-8 | unset | 441.4 s | 0 / 3187 vs A |
| A2 | 736dd7e28 | 60 | C | unset | - | 0 / 3187 vs A |
| E | d8b483725 | 60 | unset | unset | 405.7 s | - |
| D | d8b483725 | 60 | unset | C.UTF-8 | 420.2 s | 0 / 3187 vs E |

A vs E and A vs D differ only in `niji/.products-manifest` (it records the tree's head; the trees differ).

## Open (INFORMATIONAL, not this story)

A `cargo xtask so` from a jobrun shell on keke also misses a gate's entry on PATH (`~/bin/queued` first) and so on the
`cargo` tool resolved (the queued wrapper). PATH is in `layout_verdict::ENV`; whether PATH needs keying when every
tool is keyed by content is a separate question. `LC_ALL` and `LC_COLLATE` stay keyed (not measured; nothing sets
them in the gate).

## Not to redo

The byte measurements above, the gate, plants and hit on `d5fb63cdc`. Next step: none (hand-back done).
