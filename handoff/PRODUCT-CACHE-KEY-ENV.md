# PRODUCT-CACHE-KEY-ENV

Branch `task/product-cache-key-env`. Code head `d8b483725`; later commits touch handoff/ only.

## Done (in force)

* `so_cache::NOT_KEY_ENV` (read by `key_env_names`, so by the set key, the trace key and `layout_verdict::host_inputs`'
  `NIJI_*` lines) holds `NIJI_SO_READS` (as before), `NIJI_SO_VIEW`, `NIJI_SO_VIEW_OUTSIDE` (the view's socket, also
  set only in the view and also keyed before) and `CARGO_BUILD_JOBS`. `LANG` is out of `ENV_EXTRA`. D-X.277.
* Test `a_gate_entry_serves_a_plain_build_at_the_same_tree` (an entry stored with the view, reads switch and job
  count of a gate is a hit for a build with none of them and another LANG/job count); host-lines test extended.
* keke role n1, all on `d8b483725`: gate `product-cache-key-env-gate` green (1010 passed, 0 failed); plants
  `product-cache-key-env-plants` 4/4 CAUGHT (`handoff/PRODUCT-CACHE-KEY-ENV-plants.txt`); precheck green (38 checks).

## Byte measurement (job `product-cache-key-env-bytes`)

Four `cargo xtask so` builds from a clean `target/`, `NIJI_SO_CACHE=0`, environment only HOME, PATH, SHELL and
the variables below; sha256 of every file under `target/niji` and `target/product` (3187 files):

| build | CARGO_BUILD_JOBS | LANG | so/total | files differing from A |
|---|---|---|---|---|
| A | 60 | C | 417.7 s | - |
| B | 6 | C | 414.5 s | 0 / 3187 |
| C | 60 | en_US.UTF-8 | 441.4 s | 0 / 3187 |
| A2 | 60 | C | (repeat of A) | 0 / 3187 |

## The real-host hit: NOT shown yet (job `product-cache-key-env-hit`)

After the gate stored set `eb55f7aa...`, a plain `cargo xtask so` under `~/bin/gate` (the same environment) MISSED
(`ff651d74...`). Its key text (`target/so-cache/sets/<key>/key.txt`) differs from the gate's in one line only:
`host env LC_CTYPE=Some("C.UTF-8")` (gate's products step) vs `None` (plain under ~/bin/gate). The view variables,
NIJI_SO_READS, LANG and the job count no longer split the key. Not found yet: where the gate's products step gets
LC_CTYPE (no `LC_CTYPE`/`C.UTF-8` in `xtask/src/affected/`; `~/bin/gate` uses `setpriv --reset-env`).
The same build from a jobrun shell (`5f673231...`) also differs in PATH (`~/bin/queued:...` first) and so in the
`cargo` tool resolved (`~/bin/queued/cargo` wrapper vs `~/.cargo/bin/cargo`). That is outside this story (PATH is in
`layout_verdict::ENV`): INFORMATIONAL.

## Exact next step

1. Find where LC_CTYPE=C.UTF-8 enters the gate's products build (start: `ssh keke 'tr "\0" "\n" < /proc/<pid>/environ'`
   is not possible after the fact; read jobrun/gate/`shared`, and `xtask/src/affected/run.rs` step env).
2. Measure LC_CTYPE as LANG was (`~/work/PRODUCT-CACHE-KEY-ENV/bytes.sh` on keke: one build with
   LC_CTYPE=C.UTF-8 against A's sums in `~/work/PRODUCT-CACHE-KEY-ENV/bytes/A.sums`; note the role's target/ is wiped).
   Same bytes: leave LC_CTYPE out of `ENV_EXTRA` (extend D-X.277, the hit test, a plant). Different bytes: keep it,
   and make the gate's products step and a plain build agree instead (fix where it is set).
3. Re-gate, plants, then rerun `hit.sh` (in `~/work/PRODUCT-CACHE-KEY-ENV/`, label `product-cache-key-env-hit2`;
   it cuts lines at 200 columns, so read the key texts' diff, not its miss line) and show `product cache hit`.

## Not to redo

The byte measurement of CARGO_BUILD_JOBS and LANG above (all four builds identical, the repeat included).
