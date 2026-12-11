# STATIC-ARCHIVE-SPLIT: libc.a's Rust code as section-granular members, so a static link takes only what it reaches

Id: STATIC-ARCHIVE-SPLIT
Kind: code
Priority: 72
Size: L
Model: opus
Effort: high
Premise: STATIC-LINK-PULL (docs/plans/STATIC-LINK-PULL-DESIGN.md 1.2, release products of next a1f8db999):
`libc.a`'s Rust code is one member (5 076 185 bytes text), so every static program takes all of it: `empty`
5 283 623 text, `probe` 5 298 267; the same links with `--gc-sections` keep 291 580 and 344 533 (glibc 2.39:
667 565). Check the member count first (`ar t target/niji/libc.a`): if the Rust code is already several members,
re-measure before building anything.

## The change

Design L1 of docs/plans/STATIC-LINK-PULL-DESIGN.md: in `cargo xtask so`, after LTO and before the existing
per-member steps (weakening, renaming, link edges, SHSTK property), split the Rust object into one member per
allocated section, written in the object's own section order; rewrite cross-member references to local or section
symbols as hidden globals defined at the target; move each `.eh_frame` FDE (with its CIE) to its function's member;
give each member the SHSTK property and `.note.GNU-stack`. `libc.so.6` stays linked from the unsplit object. Build
checks: a `--whole-archive` link of the members equals the unsplit object's symbol set and allocated bytes.

## Bar

- Static binary text of the kit's static programs (printf, sort, cut, and every other kit program) and of `empty`
  and `probe`: within 2 % of the same link with `--gc-sections` today (design 1.1 table), measured with the kit's
  own link line (no extra flags).
- Start-up page faults of every kit static program: no worse than before (developer-flow §9); start-up instruction
  counts: no row worse.
- Static conformance suite, C++ throw tests (D-22.16) and the static-PIE tests green.
- Plants: a splitter that drops one cross-member reference, and one that loses an FDE, must each be caught.

## Out of scope

Debug sections (STATIC-ARCHIVE-NODEBUG), the tables chain (design L3), `.bss`.
