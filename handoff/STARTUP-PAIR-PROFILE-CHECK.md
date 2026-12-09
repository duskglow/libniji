# STARTUP-PAIR-PROFILE-CHECK: a counts pair refuses two trees built with different profiles

Branch `task/startup-pair-profile-check` (from origin/next 47b00a3c1). Role mei:~/w/s4. Leg 1 of the run (refreshed at
61/70 calls with the jobs running).

## What changed

- `xtask/src/so.rs`: `products_profile(dir)` reads a products directory's `.profile` (the marker `cargo xtask so`
  writes last); `built_profile(root)` now calls it.
- `xtask/src/startpair.rs`:
  - `same_profile`: refuses `PROFILE MISMATCH` (it names both trees, both profiles, and the command that builds
    each side in the other's profile: `NIJI_FULL_PROFILE=0|1 cargo xtask so`) and `PROFILE UNKNOWN` (a side with no
    marker).
  - `sides`: picks the products directory for each side. A base at `$HOME/wl/src/<40-hex sha>` (`wl_source_sha`,
    a wl_prep source tree) whose profile differs from the head's gets the head's profile by default, through
    `validation/wl_lock.sh` `wl_build_products` (it holds the sha lock, uses `WL_PROFILE=<head's>` and
    `WL_LINK=static`, and caches in `~/wl/products/<wl_key>`). `--no-base-build` refuses instead. The products the
    builder returns are checked again.
  - `link` takes the products directory separately from the source tree. Tests:
    `a_pair_across_profiles_is_refused_and_one_profile_pairs` and `a_wl_source_tree_is_a_full_sha_under_home_wl_src`
    (5/5 startpair tests pass on mei).
- The other pair tools are not affected. `wl_count.sh` and `wl_percall.sh` build both base and new through
  `wl_prep.sh` with one `WL_PROFILE`, and `wl_products_ok` already rejects a cached set of the other profile.
  `startup-pair` was the only tool that paired two arbitrary trees.

## Mixed-profile pairs in the last 3 days (step 3)

I searched the `~/logs/*.log` files on keke, mei, shiki and kanon that are less than 3 days old for startup-pair
output. For each hit I read the command from `~/logs/.cmd/<label>` and the profile of each tree from its
`target/niji/.profile`.

- MIXED (base release, head fast): mei `shadow-probe-from-hash-counts4`, `shadow-probe-from-hash-counts5` (base
  `~/wl/src/e0eb6cee9…` built by wl_prep in release, head `~/w/s1` built fast). Both read
  `WORSE startup_instr_c`, and that verdict was the profile.
- MIXED on purpose: mei `shadow-probe-from-hash-2-control` (the control that found the problem).
- Matched: keke `loader-small-parity-2-counts` and `-counts-final` (all release; bench builds), keke
  `startup-instr-layout-pads` (base = head), shiki `libm-powl-on-cores-2-startpair` (all four trees fast).
- `bench --compare` and `wl_count`/`wl_percall` are not base-vs-head tree pairs of mixed origin (see above).

## Jobs (mei)

- `startup-pair-profile-check-gate`: the direct-tier gate (`~/bin/gate 16G … cargo xtask affected --run --base
  origin/next`). It was started from a foreground ssh that a 10-minute tool limit may cut, so check that it ended
  with rc 0. If it did not end, rerun it as `-gate-2`.
- `startup-pair-profile-check-plants`: 7 plants (`handoff/STARTUP-PAIR-PROFILE-CHECK-plants.txt`), dir
  `/mnt/zram/claude/STARTUP-PAIR-PROFILE-CHECK/plants-1`.
- `startup-pair-profile-check-pair` (`~/work/startup-pair-profile-check-pair.sh`): waits for the gate, builds s4
  (fast), then (1) `--no-base-build` against the wl_prep base `~/wl/src/47b00a3c1…` (expect the refusal, if that
  tree is release), and (2) the default: the base built fast through wl_lock.sh, then a matched fast/fast pair.

## Exact next step

`ssh mei 'tail -30 ~/logs/startup-pair-profile-check-{gate,plants,pair}.log'`. Need: gate rc 0, plants all CAUGHT,
pair (1) showing the PROFILE MISMATCH text and (2) "both sides built with the fast profile" and ok. Then:
- paste the refusal message and the pair table here;
- run `cargo xtask clippy` and `static` (on mei, in s4), and `cargo xtask precheck --jobs <labels> --head <sha>`;
- add the D-X decision row if static requires one;
- squash the WIP subjects into one commit (no rebase: add a final commit with a proper subject), push, write
  `handoff/reports/STARTUP-PAIR-PROFILE-CHECK.json`, run `ops handback-check`, and hand back.

Not to redo: the log survey above, and the code and tests (green).
