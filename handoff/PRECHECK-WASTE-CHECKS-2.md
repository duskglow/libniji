# PRECHECK-WASTE-CHECKS-2: review round 1 fixes (continues handoff/PRECHECK-WASTE-CHECKS.md)

Branch `task/precheck-waste-checks-2` (stacks on `task/precheck-waste-checks`). Review: CR-PRECHECK-WASTE-CHECKS-R1,
two blocking findings, both fixed; one review note fixed (tailcost.c counter), the rest listed below.

## Decisions in force

- **Blocking 1 (self-test bypass).** `waste.rs` scans a masked copy of each file (`mask`: comments, nested block
  comments and literal contents blanked in place, multi-line, raw and byte strings and char literals too; lines and
  columns kept) and blanks only exact test-only spans (`exempt_spans`): the item / statement / field / arm under a plain
  `#[cfg(P)]` (rest of the block for `#![cfg(P)]`), and the `if cfg!(P) {` arm up to its own closing brace. P is parsed
  (`Pred`): test-only = `test`, `feature = "selftest"`, `all(..)` holding one, `any(..)` of only them. Never exempt:
  `cfg_attr`, `not(..)`, `any(..)` with a production option, `cfg!(..) || x`, the `else` arm (multi-line or one line).
  Items end at `;` or their body's brace, never at a comma (generics); fields and statements end at `,`/`;`. Unknown
  shapes fall to "counted" (a false site needs a reason line; never a silent pass). The tree's 519 calls and their
  attribution are unchanged (seed files untouched).
- **Blocking 2 (product build in precheck).** precheck `waste-counts` first asks `so::products_current`: (1) Built:
  `target/niji`'s manifest header is this tree's (`import::header_errors`: tag, clean head, toolchain, profile; a gate
  run on this head leaves it so): count at once. (2) Cached: headers staged into `target/waste/probe-release`, the set
  key taken as `cargo xtask so` takes it (`so_cache::set_present`, key text not written over `set.key`), cache index
  read: `cargo xtask so` (a copy) then count. (3) Neither, or cache off (train, NIJI_SO_CACHE=0): a NOTE naming
  `cargo xtask so && cargo xtask precheck --only waste-counts`; never a build.
  Path (1) exists because the gate's products build runs beside test steps, so its read watcher sees their reads and
  stores no set ('the build read 1434 tree file(s) outside the product cache key'): after a gate, the cache misses.
  Path (1) has no plant of its own: it is `import::header_errors`, which import.rs's tests cover.
  Measured on kanon (Broadwell E5-2699 v4): 1.65 s for the NOTE with stale products; the build it replaces took 316 s.
  After gate-3 on 04e9706e6, `cargo xtask precheck` counted (path 1): waste-counts ok in 0.9 s, precheck GREEN.

Jobs (kanon, head 04e9706e6): precheck-waste-checks-2-gate-3 (affected ok, 900 tests; FULL is the train's: so.rs,
so_cache.rs, precheck.rs), precheck-waste-checks-2-plants-3 (6 of 6 CAUGHT). Superseded: -gate and -plants (stopped to
add the tailcost.c fix), -gate-2 and -plants-2 (a45808572, before the manifest path; both green).
- tailcost.c: the counter is pinned and read with time enabled/running; a short read or a multiplexed counter exits 3
  ("cannot count", red), never a count.
- Limits: kanon (Broadwell) reads every one of the 39 tail and 9 locked rows exactly at the limits set on Haswell
  (calibration 1.00). Zen is still unverified.

## Open questions / review notes not addressed (non-blocking)

- Enforcement: `ops handback-check` runs precheck without `waste-counts`, and the gate has no counted step, so the rows
  are counted only by a precheck run after products exist (a gate run stores them). RULING NEEDED in the hand-back.
- 420 `SEED:` reasons and 368 `norow` seeds remain a labelled gap (a per-section follow-up, or pillar 1's cursor).
- Macro-generated exports (`fn $q(`) have no name: 15 calls in s16_nameservices.rs share the `?` key.
- An export that reaches a reader only through a helper is not "parsing" (strtol, strtod, sscanf, strstr: exports `-`).
- A `mod x;` declared under a test-only cfg exempts the declaration, not the file `x.rs` (counted; no call there today).
- `fputc_mem` also counts ftell's locking; the "headers staged" line of the probe is printed in precheck output.

## Next step

Round 2 review. If the ruling asks for gate enforcement: one RunStep after the products build in `affected.rs`
(`/proc/self/exe waste-counts`, skipped with its reason when there is no counter).
