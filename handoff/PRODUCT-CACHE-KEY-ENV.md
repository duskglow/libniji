# PRODUCT-CACHE-KEY-ENV (legs 1-2) and PRODUCT-CACHE-KEY-ENV-2 (review round 1)

Branch `task/product-cache-key-env-2` (continues `task/product-cache-key-env`). Code head `f935dc0e8` (ENV_EXTRA wrapped at 120 characters); later commits
touch records/ and handoff/ only. Status: COMPLETE (review CR-PRODUCT-CACHE-KEY-ENV-R1 blocking finding 1 closed by
measurement; notes 2 and 3 fixed; note 1 left as a follow-up, below).

## Done (in force)

* `so_cache::NOT_KEY_ENV` (read by `key_env_names`, so by the set key, the trace key and `layout_verdict::host_inputs`'
  `NIJI_*` lines) holds `NIJI_SO_READS` (as before), `NIJI_SO_VIEW`, `NIJI_SO_VIEW_OUTSIDE` (the view's socket) and
  `CARGO_BUILD_JOBS`. `LANG` and `LC_CTYPE` are out of `ENV_EXTRA`. D-X.277 records all of it, now with the view
  measurement (row V below). NOT_KEY_ENV's comment names the whole left-out set (it points at ENV_EXTRA's absences);
  it is module-private; JOBS_ENV is declared before it. D-X.277 cites D-X.273 for the trace outside the view.
* Where LC_CTYPE came from: python3's C-locale coercion (PEP 538). With LANG unset or `C`, python3 sets
  `LC_CTYPE=C.UTF-8` in its own environment, so every child of `tools/so_view.py` (the gate's products step) had it;
  a plain build did not.
* Test `a_gate_entry_serves_a_plain_build_at_the_same_tree`: the gate side carries the view, reads switch, job count
  and LC_CTYPE=C.UTF-8; the plain side another LANG and job count; it must hit.

## Byte measurement

Products builds from a clean `target/`, only HOME, PATH, SHELL and the variables below; sha256 of every file under
`target/niji` and `target/product` (3187 files). Legs 1-2 (jobs `product-cache-key-env-bytes`, `-bytes2`):
`NIJI_SO_CACHE=0`, plain `cargo xtask so`. Review round (job `product-cache-key-env-2-bytes3`, script
`~/work/PRODUCT-CACHE-KEY-ENV-2/bytes3.sh` on keke): cache on, empty `target/so-cache` (a miss, so the read watcher
runs as in the gate); V is the gate's products step as `affected::run::products_command` makes it:
`python3 -I tools/so_view.py <root> -- <xtask image> so` with `NIJI_SO_READS=key`, the image built first and kept
outside `target/`.

| build | tree | form | CARGO_BUILD_JOBS | LANG | LC_CTYPE | so/total | files differing |
|---|---|---|---|---|---|---|---|
| A | 736dd7e28 | plain | 60 | C | unset | 417.7 s | - |
| B | 736dd7e28 | plain | 6 | C | unset | 414.5 s | 0 / 3187 vs A |
| C | 736dd7e28 | plain | 60 | en_US.UTF-8 | unset | 441.4 s | 0 / 3187 vs A |
| A2 | 736dd7e28 | plain | 60 | C | unset | - | 0 / 3187 vs A |
| E | d8b483725 | plain | 60 | unset | unset | 405.7 s | - |
| D | d8b483725 | plain | 60 | unset | C.UTF-8 | 420.2 s | 0 / 3187 vs E |
| P | 2844a9ab5 | plain | 60 | unset | unset | 408.4 s | - |
| V | 2844a9ab5 | view (gate form) | 60 | unset | C.UTF-8 (python3) | 428.4 s | 0 / 3187 vs P |

V's log: `read watcher on this build's own view of the tree (its processes only)` (the view was made, no
`so-view: none`), product cache stored `136bff36...` (1693 products), trace stored. P stored nothing (its watcher
saw the whole tree, and the plants job was copying the role at the time). A vs E and A vs D differ only in
`niji/.products-manifest` (it records the tree's head).

P's and V's set keys differ (`6c92401f...` vs `136bff36...`). That is the measurement's form, not the view: V ran
the image directly under `env -i`, and its key text (`target/so-cache/set.key`) has no `host env CARGO...` line of
a set variable, while `cargo xtask so` runs xtask with cargo's own `CARGO_*` variables, which the `CARGO` prefix
keys. In the gate the image is the `cargo xtask affected` process, which has them; the hit job
`product-cache-key-env-hit2` (leg 2) showed a gate's entry served a plain `cargo xtask so`.

## Open (INFORMATIONAL, not this story)

* Review note 1 (follow-up story recommended): pin the products build's children's locale (e.g. `LC_ALL=C.UTF-8`),
  so that no locale variable is an input by construction and `LC_ALL`/`LC_COLLATE` can leave `ENV_EXTRA` as well.
  LANG/LC_CTYPE are measured only at C, unset, C.UTF-8 and en_US.UTF-8 (no non-UTF-8 codeset).
* An xtask image run without cargo (no `CARGO_*` run-time variables) misses an entry a cargo-run build stored, and
  the reverse; whether cargo's run-time variables (`CARGO`, `CARGO_MANIFEST_DIR`, `CARGO_PKG_*`) need keying is a
  separate question.
* A `cargo xtask so` from a jobrun shell on keke also misses a gate's entry on PATH (`~/bin/queued` first) and so on
  the `cargo` tool resolved (the queued wrapper). PATH is in `layout_verdict::ENV`.

## Not to redo

The byte measurements above, plants `product-cache-key-env-2-plants2` (5/5 CAUGHT) and gate `product-cache-key-env-2-gate` (1010 passed, 0 failed), both on `f935dc0e8` (FULL: the train's, xtask). Next step: none.
