# NIJI-SOURCE-PACKAGE: handoff (leg 1 -> leg 2)

Branch `task/niji-source-package`, head: the commit that adds this file (on top of 2547a5265). Role mei:~/w/s1.
Job scripts and the plants file are on mei in ~/work/NIJI-SOURCE-PACKAGE/: proof.sh, r185.sh, plants.txt (the same
plants are in handoff/NIJI-SOURCE-PACKAGE-plants.txt). Local copies are in ~/w/.scratch/NIJI-SOURCE-PACKAGE/.

## Done (leg 1)
- rustc 1.85.1 (trixie, offline root, `cargo check --workspace --keep-going`) fails. The causes: let chains (1.88;
  xtask 7 files, collate-root 1, core monetary/hostconf 5), `File::try_lock` (1.89; xtask so.rs, plants.rs), and
  safe `#[target_feature]` fns plus safe intrinsics (1.86/1.87; niji-math, 213 errors). Flag #8967 was ruled (owner
  11-30) as recommended: no 1.85 port and no rustc-web. Yohane packages the minimum we find, snapshots build their
  debs from the .dsc in a trixie-style root starting with the snapshot after MALLOC-SECCOMP-SSHD's, and
  rust-version is set to the truth with a check.
- trixie main also has rustc-web/cargo-web 1.96.0. With it every crate compiles, then `xtask so` stops at
  "start-up state: no .data/.bss section for ..." (about 130 statics): the product tooling keys on v0 mangling,
  which is 1.99's default and not 1.96's (`hottext::key` canonicalises only `_R...` names).
- `debian/` (format 3.0 (quilt); `control` with checked binary stanzas; `rules` over build.sh x2; placeholder
  `changelog`; `copyright` -> ../tools/deb/copyright), `tools/deb/source.sh` (orig/debian/.dsc, deterministic),
  `tools/deb/stage-release.sh` that takes .dsc/.tar.xz, steps.toml step `source` (not blocking) + kit wrapper
  `tools/snapshot/kit/source.sh`, `manifest.py lint` checks for debian/control and toolchain agreement (the pin,
  rust-version and Build-Depends), new test `debian_control_or_compiler_drift_fails_lint` in deb_manifest.rs,
  stage-release test extended, docs/install-packages.md section, release note, D-X.185 record.
- Proof so far: source.sh run twice on the role gives identical .dsc/orig/debian tarball (jobs proof-a, proof-b).
  In the offline trixie buildd root (`unshare -n`: only `lo`), with the pinned 1.99.1 copied in, `dpkg-checkbuilddeps`
  reports only cargo/rustc as unmet. dpkg-buildpackage ran but failed: the start-up trace (tools/hottext/canon_host.sh)
  runs the root's `localedef` for en_US.UTF-8 and needs the `locales` package (proof-b2). Fixed in 2547a5265
  (Build-Depends: locales). proof-a3 (dsc build + build.sh both flavours in one root) and proof-b3 (second dsc build)
  were started on 2547a5265 and are not yet read.

## Next leg, in order
1. Read proof-a3/proof-b3 (`~/bin/jobwait niji-source-package-proof-a3 niji-source-package-proof-b3` on mei; logs
   list sha256 of out/dsc/*.deb and out/ref/{system,coexist}/*.deb). Need: dpkg-buildpackage rc=0 with 9 debs, the
   two dsc builds identical, and the dsc debs identical to build.sh's. Explain and remove any difference.
2. Coordinator note 20:03Z (owner): find the LOWEST rustc that builds and passes the gate: 1.98.1, 1.97.1, 1.96.1
   (rustup stable is fine), then 1.95.0 if 1.96's blocker is only a flag or default. First set
   `-Csymbol-mangling-version=v0` explicitly in the products' rustflags (xtask/src/so.rs `ProductBuild::command`,
   e.g. in `RELEASE_DEBUG_RUSTFLAGS`' chain or a new const for every product), and check that 1.99.1's products stay
   byte-identical. For each version record: builds or not, the first failure by cause (feature + stabilising
   version, or flag/default). The lowest that builds needs a full gate green on it. Stop at the first real feature
   blocker of the ruled-out kind.
3. Then set the truth: Cargo.toml rust-version = that minimum. manifest.py `toolchain_errors` currently requires
   rust-version == the pin's X.Y and Build-Depends >= the pin. Change it to rust-version = a declared minimum that
   Build-Depends names (`rustc (>= MIN)`, `cargo (>= MIN)`), keep the pin as what the gate tests, and update the
   drift test's cases. Fix docs/toolchain.md section 1 (it says minimum 1.85 and channel stable; the pin is 1.99.1;
   check the rustc -vV/cargo -V rows), CONTRIBUTING.md line 68 ("Rust stable": name the minimum and the pin), and
   grep for other Rust version statements. Update D-X.185, the release note and the install-packages section.
4. A check that keeps rust-version true (owner): the cheapest that really builds with the minimum, e.g.
   `cargo check` of the product crates with that toolchain in precheck or the gate. Say what it costs.
5. Gate (`cargo xtask affected --run`; Cargo.toml changed, so expect FULL escalation: then precheck + the deb tests,
   and "FULL: the train's"), plants (`cargo xtask plants ~/work/NIJI-SOURCE-PACKAGE/plants.txt --dir
   /mnt/zram/claude/NIJI-SOURCE-PACKAGE/plants-1 --timeout 600`; add plants for the mangling flag / version check),
   the final proof on the final head (proof.sh ROLE OUT COMMIT EPOCH REF; edit the toolchain dir in it if the minimum
   is not 1.99.1), report json, hand-back. Tell the coordinator the commit for Yohane.

## Decisions in force / do not redo
- Byte identity is between builds in one root (dsc vs build.sh). Today's snapshot debs come from Ubuntu 24.04
  (gcc 13.3), so they can never equal a trixie rebuild; the owner moved snapshots to the .dsc build.
- Do not squash: the WIP commits stay (no force push). Add the final commit on top.
- INFORMATIONAL for the report: the coexist packages (niji6, niji6-dev) carry `Source: niji` with their own
  version 0.0~snapshot..., which is not the source version. Debian Policy 5.6.1 wants `Source: niji (<source
  version>)` then, and an archive tool may refuse it. This is not changed yet because it changes the coexist bytes.
  Also, the start-up trace reads host inputs (kernel, the root's localedef), so layout identity across builders is
  unproven.
