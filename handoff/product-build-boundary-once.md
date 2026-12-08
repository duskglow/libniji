# PRODUCT-BUILD-BOUNDARY-ONCE: handoff

Branch `task/product-build-boundary-once` (base next 16befcb7e). Role shiki:~/w/sh1. Scratch on shiki:
`/mnt/zram/claude/PRODUCT-BUILD-BOUNDARY-ONCE/m/{before,after,exp}` (rustc logs per step, product sha256 lists);
scripts `~/work/PRODUCT-BUILD-BOUNDARY-ONCE/{measure.sh,wrap.sh,exp.sh}` (a RUSTC_WRAPPER logs every rustc call:
crate, features, target dir, seconds). Decision D-27.101.

## What changed

1. (b) `crates/boundary/build.rs` watches `csys/src` (whole) plus every file outside it its compiles read (`-MD -MF`;
   parser `crates/boundary/csys_deps.rs`, shared with xtask), not all of `csys/`. Residual, named: `entry.S`,
   `compat_aliases.S`, `ld_names.S` share `csys/src/machine` with compiled sources; cargo watches a directory
   recursively, and watching the directory is what notices an added or removed source (3 sources were added there
   in the last 60 days), so they stay watched. `cargo xtask so` checks the watch after every product build
   (`check_boundary_watch`). `start/notes.inc` is read only by `entry.S`, so it is not watched.
2. (a) `crates/ldconfig-bin` asks for localedef's boundary features (a superset), so `ld-pie` builds boundary 2x not 3x.
   Kept apart, measured (exp-a): `ld` with the unified set changes ld.so's bytes (LAYOUT-LDSO-WINDOW: its one
   codegen unit fixes its start-up pages); libm+libresolv on one set fails the product build; `runtime` (export)
   would put every libc name into libm/libresolv's archives. So 6 -> 5 boundary compiles per product build.
3. #128 (#7456): `build_native_ld` refuses another tree's products before it builds (as ldso-trace does).

## Before / after (shiki, fast unless noted, NIJI_SO_CACHE=0, fixed tag; wall s, load in brackets)

| build | boundary compiles | early-builds-wait | so/total |
|---|---|---|---|
| cold fast | 6 -> 5 | 51.9 -> 0.0 | 490 [6-20] -> 612 [30, beside my gate+plants] |
| no change fast | 0 -> 0 | 0 -> 0 | 319 -> 321 |
| crates/abi comment (boundary train) fast | 6 -> 5 | 57.8 -> 0.0 | 372 [10] -> 403 [27, beside gate+plants] |
| csys/util comment fast | 6 -> 0 | 27.4 -> 0.0 | 320 -> 240 |
| csys/src/version.c comment fast | 6 -> 5 (still rebuilds: proven) | 20.0 -> 0.0 | 416 -> 323 |
| cold release | 6 -> 5 | 0 -> 0 | 646 [5-9] -> 567 [2-4] |
| crates/abi comment release | 6 -> 5 | 0 -> 0 | 588 [2-6] -> 533 [2-8] |

Before, the ld-pie chain (ld 84-98 s, ldconfig 122-144 s, localedef 80-135 s of one-unit boundary compiles, one after
another) was the critical path of fast builds; after, the main thread never waits for it. Fast-build walls of the
after pass ran beside my own gate and plants (load 27-30) and are not comparable; the counts and the wait are.

Products: byte-identical in all four compared states except `ldconfig` (new feature set: its archive carries code
the link drops), `.products-manifest` (lists ldconfig's hash) and `libm.so.6.source-digest` (digest of the changed
sources). libc.so.6, libc.a, ld.so, libm, libresolv, localedef, utilities unchanged.

## #37 (measurement only) and #70

#37: ld.so's boundary compile at one codegen unit is 82-98 s on shiki (fast/release); after this change it is off
the critical path (early-builds-wait 0 everywhere). Recommendation: no change; the constraint applies to exactly
the costly crate, and more units would need a layout-check proof first. #70: still real by code reading
(`target/product` and `target/niji` are fixed under the source root whatever CARGO_TARGET_DIR says; ~345 sites read
`target/niji`): not a small same-file fix, so not done here; next: one product-dir function honouring CARGO_TARGET_DIR.

## Jobs (shiki)

gate2 rc 0 (affected bounded set, 93 targets), plants3 6/6 CAUGHT, measure-before, measure-after2, exp-a.
Superseded: gate (clippy: unused doc comment, fixed), plants (killed for resync), plants2 (2 WARN-NO-MSG: message
regexes fixed), measure-after (killed for resync), check1/check2 (dev compile checks).
