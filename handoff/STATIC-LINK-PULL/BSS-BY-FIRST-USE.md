# BSS-BY-FIRST-USE: the large rarely used arrays out of .bss

Id: BSS-BY-FIRST-USE
Kind: code
Priority: 40
Size: M
Model: opus
Effort: medium
Premise: STATIC-LINK-PULL (docs/plans/STATIC-LINK-PULL-DESIGN.md 1.5): `libc.so.6` and a default static link carry
about 765 KB of `.bss` (glibc 2.39: 55 KB shared, 22 KB static); the largest arrays are
`niji::locale::classes::FILE_TABLES` 278 528, `classes::POOL` 131 336, `niji_legacy::global_locale::SLOTS`
114 688, `niji_boundary::heap::RESERVE_MEM` 65 536. Run after STATIC-ARCHIVE-SPLIT (sizes re-measured on it).

## The change

Design L4: allocate each of these at first use from the existing page-mapping primitive (pillar 5, "pay for what you
use", docs/plans/EFFICIENT-BY-CONSTRUCTION-DESIGN-ANALYSIS.md), keeping the C locale's slot and table static.

## Bar

- VmSize at start of main of `empty`, `probe` and the kit's static and dynamic programs: down by the moved bytes.
- Start-up faults and instruction counts: no row worse; per-call counts of the locale and heap rows: no row worse.
- Plants on the first-use path (a missing initialisation, a double initialisation under threads).
