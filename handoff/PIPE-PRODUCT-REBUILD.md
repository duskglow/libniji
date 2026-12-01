# PIPE-PRODUCT-REBUILD: evidence only (premise false, no fix)

Branch `task/pipe-product-rebuild`, based on next 0b286138f. No code change. Verdict DO NOT LAND (evidence only).
The coordinator accepted challenge #9034: the trend alerts #3505/#3506 come from the mix of trains, not from a
regression.

## Finding

- keke's ci-instr (Zen 1) has been bimodal since at least 11-25 (40 runs from 11-25 to 12-01):
  - about 310 to 410 s of `so/total` when no product input changed, with every cargo step at 0.1 s;
  - about 830 to 975 s when one did, with the same step profile as 231637e58. Examples:
    - 227f90c04: early-cargo-ld 143, cargo-libc 194, cargo-libresolv 117, placeholders 120, total 928;
    - 0b2cb1194, 6c7386544, 0f7aa0180;
    - dbb8c346f, 16e03637e;
    - 2a5cf6ab1;
    - 1b1b11005 to c6d2c5a03, five trains in a row.
- The last four trains each rebuilt:
  - be4224934: 8 files in crates/boundary and crates/rt (MALLOC-SECCOMP-SSHD).
  - b8c88b31b: crates/boundary/src/posix/s10_math.rs and crates/libm-so/compat_aliases.S.
  - 57a1ebc69: not on origin; it ran during MALLOC-SECCOMP-SSHD's work and could not be diffed.
  - 231637e58: see the open question below.
- Mechanism: `NIJI_BUILD_TAG` (so.rs `source_hash_tag`, a hash of every product source) is read with `option_env!` by
  niji-boundary and niji-ld. Their dep-info tracks it, so any product source change rebuilds both, and through them
  every product crate in every feature set and target directory.
  - Fingerprint line (Skylake-SP role, cargo 1.99.1, `CARGO_LOG=info`):
    `dirty: FsStatusOutdated(StaleItem(ChangedEnv { var: "NIJI_BUILD_TAG", previous: Some("probe-f"), current: Some("probe-g") }))`
    for niji-ld.
  - niji-boundary logs `stale: changed env "NIJI_BUILD_TAG"`, then `dirty: FsStatusOutdated(StaleDepFingerprint ...)`.
- Ruled out (each measured):
  - v0 mangling: every product unit in keke's ci-instr target/product holds identical rustflags, v0 included. The
    units differ only by features. The existing test `so::tests::product_builds_sharing_a_target_directory_build_alike`
    already guards against builds that share a target directory disagreeing on flags.
  - msrv: it builds in `target/msrv`.
  - root `rust-version`: changing 1.95.0 to 1.95.1 left niji-boundary fresh, in place and with the same unit hash
    (job rv2).
- Role runs (Skylake-SP), `cargo xtask so`:

  | Run | so/total | cargo steps |
  |---|---|---|
  | warm | 169.8 s | all 0.0 s |
  | tag changed (A) | 230.6 s | cargo-libc 24.8, early-cargo-ld 58.0, early-cargo-ldconfig 71.4, early-cargo-localedef 56.3, cargo-libresolv 15.0, cargo-libm 18.1 |
  | tag restored (B) | 233.5 s | same as A |
  | unchanged (C) | 2.4 s | everything cached |

  libc.so.6 (a0b45c9f...) and ld-linux-x86-64.so.2 (4b075431...) were byte-identical across all runs.

## Open question

The exact trigger of 231637e58's own rebuild on keke is not proven.
- By `tag_covers`, its tree differs from eace848aa only in root Cargo.toml and crates/core/tests (neither is in the tag).
- rust-version is ruled out.
- No other job used ~/w/ci-instr, and no other tag-covered file there has an 11-30 mtime that survives. Later trains
  rewrote the units, so the state that would show the trigger is gone.
- To confirm on the next occurrence, ci-instr would need `CARGO_LOG=info` on its `cargo xtask so` and a grep for
  `dirty:`. Note that cargo 1.99.1's target is `cargo::compiler::fingerprint`; the `cargo::core::...` filter prints
  nothing.

## Do not redo

Flag tests, msrv, rust-version: all measured above.

## Next step (separate story, owner optional per coordinator)

Narrow what a tag change invalidates: only the crate that reads `NIJI_BUILD_TAG`, not niji-boundary, which every
product build compiles.
