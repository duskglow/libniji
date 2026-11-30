# NIJI-SOURCE-PACKAGE: handoff (leg 2)

Branch `task/niji-source-package`; code head 3943bc863 (this note and the report are prose on top). Role mei:~/w/s1.
Job scripts on mei in ~/work/NIJI-SOURCE-PACKAGE/ (proof.sh, mv.sh, plants.txt); local copies in
~/w/.scratch/NIJI-SOURCE-PACKAGE/. The plants are in handoff/NIJI-SOURCE-PACKAGE-plants.txt.

## Done
- Leg 1: `debian/` (3.0 (quilt)), `tools/deb/source.sh` (deterministic orig/debian/.dsc), stage-release and the snapshot
  step `source`, the lint of debian/control, docs, release note and D-X.185. rustc 1.85 is ruled out (owner 11-30).
- Leg 2:
  - The .dsc build stopped at the start-up data proof (`tools/hottext/startup_data.py`), which needs perf. A build
    root cannot run perf, and the list is declared by rule, so `debian/rules` sets `NIJI_STARTUP_DATA_TRACE=skip`.
    That variable skips only the trace and leaves the written list the same.
  - The products state `-Csymbol-mangling-version=v0` (align.rs `PRODUCT_RUSTFLAGS`). With 1.99.1, the products with
    and without the flag are byte-identical (1684 files; mv jobs flag199 and noflag199).
  - `cargo xtask so` builds fully with 1.95.0 and 1.96.1 (rustup, no rust-src; jobs mv-v195c and mv-v196c). With
    rust-src installed, the toolchain path leaks into the panic locations and PRODUCT-PATH-REMAP fails (documented in
    docs/toolchain.md). 1.97.1 and 1.98.1 were not built: a lower release already passed. Nothing below 1.95.0 was
    tried (the coordinator's list stopped there).
  - Cargo.toml `rust-version = "1.95.0"` (an exact release). Build-Depends are `cargo`/`rustc (>= 1.95.0)`.
    manifest.py lint requires Build-Depends == rust-version <= the pin. The new precheck check `msrv` runs
    `rustup run <rust-version> cargo check --workspace --lib --bins` on both workspaces in target/msrv: 47.5 s cold
    on mei, and a note where that toolchain is not installed. clippy.toml `msrv = "1.85"` keeps the lint set as it was.
    Without it, the new rust-version enables the version-gated lints tree-wide (collapsible_if into let chains,
    is_multiple_of, as_chunks: 17+ sites before clippy stopped).
  - Docs: toolchain.md section 1 (the pin's rustc/cargo rows, the minimum, the rust-src note), CONTRIBUTING.md,
    README.md, install-packages.md, the release note and D-X.185.

## Jobs on code head 3943bc863 (mei), results
- gate-min: green gate (affected: ok). Despite its label it ran with the PIN 1.99.1: ~/bin/gate drops RUSTUP_TOOLCHAIN
  from the outer shell, so export it inside the gate's sh -c.
- gate-195 (rustc 1.95.0, exported inside): products, every xtask suite and the niji and niji-math tests ok
  (948 passed). Red only for clippy and static, because the minimal 1.95.0 toolchain had no clippy component.
  lint-195 (clippy added): static rc=0, and clippy 1.95 rc=1 with 24 lints of its own release's set
  (nonminimal_bool, manual !Range::contains) that the pinned clippy does not raise. Clippy is the pin's tool.
- plants (plants-2): 13 of 13 caught.
- proof-a4: the .dsc built with rustc 1.95.0 in an offline trixie buildd root gives the nine debs (dpkg-buildpackage
  rc=0), byte-identical to build.sh's (both flavours) in the same root. proof-b4: a second .dsc build, identical.

## Open / informational
- Coexist packages carry `Source: niji` with their own version (Policy 5.6.1); not changed (it changes the coexist bytes).
- The start-up trace reads host inputs (the kernel, the root's localedef), so layout identity across builders is unproven.
- CI hosts other than mei need `rustup toolchain install 1.95.0 --profile minimal` for `msrv` to run (until then a note).
- The default (trace on) of NIJI_STARTUP_DATA_TRACE has no plant-catching test (it would need perf on built products).

## Next step
None for this story beyond landing. Give Yohane the commit (the minimum is 1.95.0; 1.99.1 is what the gate tests).
