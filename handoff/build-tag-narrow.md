# BUILD-TAG-NARROW: handoff

Branch `task/build-tag-narrow`, base next 20ab6d4fb. Role shiki:~/w/sh1. Scratch (chisato): ~/w/.scratch/BUILD-TAG-NARROW/
(measure.sh, measure2.sh, m1-summary.txt before, m2-summary.txt after, the job scripts).

## What changed (D-27.100, records/decisions/D-27/D-27.100.toml)

The build tag (D-27.22, the D-27.78 source hash) is a link input, not a compile input. No product build sets
`NIJI_BUILD_TAG` and no crate reads it. `cargo xtask so` assembles the tag into an object defining
`__niji_build_tag` (`so::tag_object`) and links it into `libc.so.6` (in `.rodata1`, at the start of the start-up
read-only group; exported at NIJI_PRIVATE), `ld.so` (local) and the freestanding programs (gc'd there: nothing reads
it, as before). The loader declares it in `crates/boundary/src/arch/mod.rs` (the loader-only seam that may declare
externs and that the boundary+ld test run covers) and passes it to `niji_ld::start::private::find(.., ours, ..)`.
New check after every build: `check_products_tag` (libc.so.6 and ld.so both carry this tree's tag). `libc.a` no
longer defines the tag (a static program never read it). `carries_tag` unchanged.

## Before / after (shiki, `cargo xtask so` so/total, s; one appended comment line; host load varied 5-20)

| change in | fast before (hash / const tag) | fast after | release before (hash / const tag) | release after |
|---|---|---|---|---|
| crates/locale (leaf: localedef only) | 311 / 122 | 119 | 647 / 175 | 142 |
| crates/libm-so (leaf: libm only) | 308 / 79 | 86 | 571 / 247 | 134 |
| crates/abi (under niji-boundary) | 342 / 383 | 352 | 940 (host load) / 455 | 399 |
| no change | 3.9 | 3.4 | 4.0 | 3.5 |

Before, any product source change recompiled boundary/ld and every product crate in all six product builds (every
early-cargo/cargo step ~20-150 s). After, a leaf change recompiles only its own product (e.g. libm-so: cargo-libm
40.7 s release, every other cargo step 0.0 s); a change under niji-boundary still rebuilds everything (unchanged).
Premise correction (coordinator, #9181): the lever is leaf trains and leaf developer iterations only; 35 of 36 product
trains since 11-24 changed a crate under niji-boundary. Not started here (coordinator briefs them): (a) unifying
boundary's feature sets (boundary compiles 6x per product build), (b) boundary/build.rs watching only what it
compiles (it watches all of csys/; 2 of 36 trains were csys/util-only).

## Proof

Unit test `so::tests::the_tag_object_holds_this_builds_tag_and_both_products_must_carry_it`; start-up check test
crates/ld/tests/reloc.rs `reloc_libc_build_tag_mismatch_refused` (unchanged); plants handoff/BUILD-TAG-NARROW-plants.txt
(10). Jobs on shiki: build-tag-narrow-precheck3 (GREEN), -gate, -plants, then -startup (`cargo xtask test`;
`NIJI_FULL_PROFILE=1 cargo xtask so && NIJI_FULL_PROFILE=1 cargo test -p niji --test hot_text_products`).

## Status (shift 3)

Done on shiki: build-tag-narrow-gate GREEN (head 8eb911a43; `FULL: the train's (xtask/src/so.rs, xtask/src/startup_ro.rs:
xtask commands are part of the gate)`), build-tag-narrow-startup GREEN (`cargo xtask test`; full-profile so +
hot_text_products). build-tag-narrow-plants: 10/10 failed the mutant, 7 CAUGHT, 3 WARN-NO-MSG: all three were
caught by `cargo xtask so`'s product checks (a loader that stops reading its tag drops `__niji_build_tag`, so
check_products_tag refuses ld.so) before the named test ran. Fixed in 9e2451e53: start-check-compares-nothing
now keeps the tag read (`&& ours[0] == 0`, never true) so it reaches the reloc test; the other two name the build
check's message. build-tag-narrow-plants2 (the fixed file): 10/10 CAUGHT.

Next: precheck job build-tag-narrow-precheck4 (`cargo xtask precheck --jobs
build-tag-narrow-gate,build-tag-narrow-plants2,build-tag-narrow-startup --head <sha>`), handback-check, hand-back.
SUPERSEDED: build-tag-narrow-plants (3 WARN-NO-MSG, file fixed), precheck1/2 (red: unsafe-audit extern site,
coverage), build1/2.
