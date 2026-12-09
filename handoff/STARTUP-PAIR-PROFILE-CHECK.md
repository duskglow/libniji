# STARTUP-PAIR-PROFILE-CHECK: a counts pair refuses two trees built with different profiles

Branch `task/startup-pair-profile-check` (from origin/next 47b00a3c1). Role mei:~/w/s4. Leg 2 of the run (leg 1 refreshed at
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

## Proof (mei, leg 2)

- Test: `a_pair_across_profiles_is_refused_and_one_profile_pairs` (release base + fast head refused both ways, an
  unmarked side refused, two fast trees and two release trees pair, a wl_prep base in the other profile is
  built in the head's) and `a_wl_source_tree_is_a_full_sha_under_home_wl_src`.
- The refusal on a real mixed pair (job `startup-pair-profile-check-refusal`: base `~/wl/src/0ab0c5325…`, release,
  built by wl_prep; head s4, fast; `--no-base-build`):

  ```
  startup-pair: PROFILE MISMATCH: the base ~/wl/src/0ab0c5325cdf283084946b4b28ac84300a43b9b5 was built
  with the release profile, the head /mnt/zram/claude/w/s4 with the fast profile (each products directory's
  .profile, written by `cargo xtask so`). A pair across profiles counts codegen, not the change. Build the base in
  the head's profile: `cd ~/wl/src/0ab0c5325… && NIJI_FULL_PROFILE=0 cargo xtask so`; or the head in the
  base's: `cd /mnt/zram/claude/w/s4 && NIJI_FULL_PROFILE=1 cargo xtask so`. A base primed for wl_prep
  (~/wl/src/<sha>) is built in the head's profile by default (--no-base-build refuses instead).
  ```

- The real matched pair (job `startup-pair-profile-check-pair`, default mode, base `~/wl/src/47b00a3c1…` = this
  branch's merge base, which held no products: the tool took its fast products from `validation/wl_lock.sh`):

  ```
  startup-pair: both sides built with the fast profile (~/wl/products/47b00a3c1…, /mnt/zram/claude/w/s4/target/niji)
  | row | base min / median / max | head min / median / max | head - base (median) | verdict |
  | startup_instr_c | 2273 / 2273 / 2273 | 2273 / 2273 / 2273 | +0 | ok |
  | startup_instr_printf | 59093 / 59098 / 59104 | 59085 / 59093 / 59097 | -5 | ok |
  | startup_instr_setloc | 54281 / 54281 / 54281 | 54281 / 54281 / 54286 | +0 | ok |
  | startup_instr_wctype | 54761 / 54766 / 54773 | 54761 / 54761 / 54766 | -5 | ok |
  | startup_kinstr_c (user+kernel) | 157831 / 160028 / 161928 | 155762 / 159542 / 161259 | -486 | ok |
  startup-pair: ok (5 rounds per side)
  ```

  The change touches only xtask, so +0 on startup_instr_c is what we expect, and it shows the pair now measures the change, not the
  profile (the premise's +25 came from the profile alone). Run (1) of that job had a wl base with no libc.a yet, so it
  printed the missing-products message. The refusal job above is the real mixed pair.
- Side effect to note: `wl_build_products` built the fast set inside `~/wl/src/47b00a3c1…/target/niji` (its
  `.profile` is now `fast`) before caching it in `~/wl/products/`. That is the existing wl_lock.sh behaviour, not
  this change.

## Jobs (mei)

- `startup-pair-profile-check-gate` rc 1: only `cargo xtask static` (private-paths: the test fixture the short fixture home,
  now `/home/user`, a documented placeholder). Fixed in a1d1d9915; `static` rc 0 by hand on mei.
- `startup-pair-profile-check-gate-3` rc 1: every code step ok; static failed on home paths in this handoff (synced mid-run), now `~`. `startup-pair-profile-check-gate-4`: the gate on the final head.
- `startup-pair-profile-check-plants` stopped at baseline: a plant mutation held a `|` (the field separator).
  Fixed; rerun as `startup-pair-profile-check-plants-2` (dir `/mnt/zram/claude/STARTUP-PAIR-PROFILE-CHECK/plants-2`).
- `startup-pair-profile-check-pair` rc 0 and `startup-pair-profile-check-refusal` rc 0 (above).

## STARTUP-PAIR-PROFILE-CHECK-2 (continuation, branch `task/startup-pair-profile-check-2`, role keke:~/w/r2)

- Why the verify was red: leg 2's report named the failed `startup-pair-profile-check-gate-3` in `jobs` next to
  the green `-gate-4` (rc 0, 852 tests, static ok). The verifier read gate-3's rc 1. No code defect. gate-3 failed
  on `static` private-paths in this handoff, and that was fixed before gate-4.
- Fix: no code change. Clippy and `static` are clean on the inherited head (keke). The gate and plants were rerun on
  this branch's final head on keke as `startup-pair-profile-check-2-gate` and `startup-pair-profile-check-2-plants`
  (`/dev/shm/claude/STARTUP-PAIR-PROFILE-CHECK-2/plants-1`). Only those runs are in the report's `jobs`. Every
  mei job above is superseded (an older head and another role).

## Exact next step

None: land. Not to redo: the code, the tests, the log survey and the two pair runs.
