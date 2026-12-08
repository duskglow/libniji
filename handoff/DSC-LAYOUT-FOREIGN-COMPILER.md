# DSC-LAYOUT-FOREIGN-COMPILER: the window count reports, not blocks, with a compiler other than the pinned one (D-X.188)

Branch `task/dsc-layout-foreign-compiler`, code head `0da6342e9` (handoff commit on top). Role mei:~/w/s1 (Skylake-SP). Scratch: mei `~/work/DSC-LAYOUT-FOREIGN-COMPILER/`
(dsc.sh, root-in.sh, root-user.sh, byte.sh, base/), `/mnt/zram/claude/DSC-LAYOUT-FOREIGN-COMPILER/` (root/out: build
logs and the 18 .debs; bi-head, bi-base: the byte comparison trees; plants-*).

## Yohane's log (copied read-only from shiki's /var/tmp/aqours/nijidsc/snapshot-2026-12-02.1/)
13 contracts checked, 12 ok. WINDOW-BIN-BYTES: every bin within its bytes (bins 0-8; headroom 696, 3381, 4287, 33206,
2630, 682, 159, 868, 854), data bins and .rodata1/.data1 within budget; only the windows per mode broke:
`tool 3/2` (windows 0x410000, 0x420000, 0x430000 = bins 0-2), every other mode at budget. Compiler: Yohane's
Debian-built rustc 1.95.0, LLVM 21.

## Change (D-X.188, amends D-X.145)
- `xtask/src/layout.rs`: `compiler_identity` reads `rust-toolchain.toml`'s `channel` and `rustc -vV` (`$RUSTC`, else
  `rustc`, run in the tree); `foreign_compiler` compares `release` only; `window_counts_report` gives `None` (block) or
  the report heading (D-X.145 for the fast profile, D-X.188 for a foreign compiler). Unreadable channel or rustc:
  blocks as before.
- `xtask/src/binbudget.rs`: `Budgets::counts_block: bool` -> `counts_report: Option<String>` (the heading).
- Why release only: Debian's build carries a real commit hash (`rustc 1.96.0 (ac68faa20 2026-05-25) (built from a
  source tarball)`), taken from upstream's tarball, so the hash does not tell a distribution build of the pinned release
  apart; LLVM would, but needs a second pinned record that a pin bump could leave stale (which would make our own
  builds silently non-blocking). Residual: a distribution rustc of exactly 1.99.1 still blocks (as today).
- `layout/contracts.tsv` reason text, the D-X.188 record (records/ only; the view is the train's), release note.
- Test name `window_counts_block_in_the_shipped_profile_only` kept: D-X.145's record cites it (a rename broke static).

## Proof
- .dsc (head tree, serial 91) in an offline trixie buildd root, Debian rustc-web 1.96.0 (LLVM 22.1.8): both flavours,
  13 contracts ok, windows per mode all at budget (`tool 2/2`): the budget is not exceeded by this compiler.
- Forced case (same tree, `windows-release tool:0`, serial 92), same root: both flavours print
  `WINDOW-COUNT REPORT (non-blocking, D-X.188: built with rustc 1.96.0 (LLVM 22.1.8), not the pinned 1.99.1 ...)` and
  `mode tool: 2 windows of 65536 bytes > windows-release 0`; 13 contracts checked, build completes; 18 .debs.
- Rustup (pinned 1.99.1) `cargo xtask so`, NIJI_PLANTS_BUILD_TAG fixed, base vs head: 1688 of 1688 files identical.
- Plants (handoff/DSC-LAYOUT-FOREIGN-COMPILER-plants.txt), gate (direct tier; FULL is the train's).

## Open / next step
None for this story. Yohane can rebuild the next snapshot's .dsc unchanged. Not done: a run with a 1.95.0 compiler
(none on the mirror or mei); the forced case stands in for the over-budget path.
