# AFFECTED-SELECTION-FOLLOWUPS: xtask affected selects less and loads faster

Branch `task/affected-selection-followups`, head: see `handoff/reports/AFFECTED-SELECTION-FOLLOWUPS.json`.
Decision D-X.199. Plants: `handoff/AFFECTED-SELECTION-FOLLOWUPS-plants.txt` (12).

## What changed (xtask/src/affected.rs)
1. **Support files by what a target compiles.** `Target::uses`: the Rust files of the target's support directories it
   compiles, followed from its own source through `#[path]`, `mod` and `include!` (`support_edges`; over-approximates by
   file name; `None` = cannot tell -> all files, the old rule). `support_users` maps a changed support `.rs` to those
   targets; no target known to compile it -> the directory rule (a new file, or one only something else reads).
   A target's text/refs/sections/products now hold only the support Rust files it compiles (non-Rust kept).
   New: a target of another crate that includes the file by path (`../../core/tests/support/verdict.rs` in
   niji-math tests, `helpers/exec_stage.rs` in 3 niji-ld tests) is selected; base selected neither.
2. **Prefilter** `SymSet` (first byte + length bitmasks) before the SipHash lookup in `sym_refs`.
3. **ld.so.** Premise checked on next bc8a2e538: `crates/boundary/src/ld/*.rs` selected 0 test targets (direct).
   `Image::ldso` (modules of `off` gated on a feature `crates/ld-so` enables: boundary `ld`, `arch`) -> every niji-ld
   products target (27, incl. `exec_stack`), all tiers.

## Evidence (shiki, scripts in the role's work dir: compare.sh, cmp.py, depinfo.sh)
- Ground truth: dep-info (`.d`) of every test target of niji, niji-boundary, niji-math, niji-mathtools, niji-abi,
  niji-locale, niji-ld (`cargo test --no-run`). 34 commits from next (9 changing Rust support helpers, 6 boundary
  `ld/`) + every Rust support file + 3 ld/arch probes: **0 dep-info misses**; support selections equal the dep-info set
  (timeout.rs 157 -> 45, oracle.rs 157 -> 65, contain.rs 157 -> 73, skip_note.rs 157 -> 81, helpers 10 -> 3 (+3 niji-ld),
  products/mod.rs 37 -> 12, math support 18 -> 1/5/6).
- Source-only commits that change other files also drop targets whose old match came only from support files they do
  not compile (heap.rs commits: 211 -> 156, 220 -> 171; e.g. `crt_products` "names `fork`" via a support file it does
  not compile). Sound, because `uses` includes every support file that target's dep-info lists.
- ld commits: +26/27 targets each (exec_stack among them).
- Load (`affected --list` on docs/plants.md, 7 interleaved runs): 13,037,974,999 -> 11,170,764,313 instructions:u
  (median, -14.3%), wall 2212 -> 1895 ms (median).
- `verdict.rs`/`verdict_programs.rs`: no core target compiles them, so core keeps the directory rule (157); the
  niji-math includers are now added.

## Open / next
- The remaining load profile: `StrSearcher::new` ~14% (many `str::contains` with fresh needles in load), refs_closed 6%.
  Not touched here.
- Not checked: whether a change to boundary's ldconfig-only module (`ldconfig`) selects the tests that run the built
  ldconfig; the same shape of rule would apply (manifest `crates/ldconfig-bin`).
