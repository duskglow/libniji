# STATIC-ARCHIVE-NODEBUG: no DWARF in the shipped libc.a members

Id: STATIC-ARCHIVE-NODEBUG
Kind: code
Priority: 60
Size: S
Model: sonnet
Effort: medium
Premise: STATIC-LINK-PULL (docs/plans/STATIC-LINK-PULL-DESIGN.md 1.3): a static `probe` linked with `--gc-sections`
is 14 475 128 file bytes for 344 533 bytes of text; 13.9 MB of it is the Rust member's line-table DWARF
(SYS-DBG-PACKAGE-2), which a static link copies whole. The host's `libc.a` has no debug sections. First check what
`debian/` already does to `libc.a` (a Debian helper may strip it already; then only the build tree's archive and
the kit are affected, and the brief shrinks to that).

## The change

Design L2: strip debug sections from `libc.a`'s members in the shipped products; if the debug package is to cover
static programs, put the unstripped archive in it. `libc.so.6`'s debug information is untouched.

## Bar

- File bytes of every kit static program: down by the DWARF share (about 13.9 MB each), allocated sections identical
  (`readelf -S` compare of allocated sections before and after).
- Start-up counts and faults unchanged (no mapped byte changes).
- A test that `libc.a`'s members carry no `.debug_*` section; plant: the strip step skipped.
