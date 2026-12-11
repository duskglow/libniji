# STATIC-LINK-PULL handoff (planning)

Branch task/static-link-pull. Deliverable: docs/plans/STATIC-LINK-PULL-DESIGN.md and four code briefs in
handoff/STATIC-LINK-PULL/ (STATIC-ARCHIVE-SPLIT, STATIC-ARCHIVE-NODEBUG, STATIC-TABLES-BY-NEED, BSS-BY-FIRST-USE).

## Findings in force

- libc.a's Rust code is ONE archive member (fat LTO, 1 CGU; thin-LTO fast profile too), so every static program,
  even `int main(){return 0;}`, links all 5.28 MB of text. `--gc-sections` keeps 0.29 MB for that program (glibc
  static: 0.67 MB). Member granularity is the whole cause for small programs. Fix: split the LTO object into
  section-granular members in `cargo xtask so` (design L1).
- 13.9 MB of every static binary file is the Rust member's line-table DWARF (L2).
- Under gc, coreutils programs keep ~640 KB of iconv CJK/JIS tables via gettext -> iconv dispatch, and ~300 KB of
  Unicode tables (root not confirmed) (L3).
- Start-up faults barely depend on image size (probe 34 default / 31 gc / 42 glibc): the gain is VmSize, file
  bytes and page cache, not faults. Do not promise fault gains.

## Measurement jobs (scratch, Zen 1 role mei:~/w/s1; scripts in ~/work/static-link-pull/)

- static-link-pull-so: `cargo xtask so` (fast profile) on the role, rc 0.
- static-link-pull-measure-rel: failed (cut link missed set-fields.o); superseded by
- static-link-pull-measure-rel2: release products of next a1f8db999 (~/wl/products/<sha>-release), rc 0; outputs
  in /dev/shm/claude/STATIC-LINK-PULL/rel2 (maps, gc maps, *.analysis, *.bysrc).
- static-link-pull-whylive: rust-lld `--why-live` chains and the libc.so.6 breakdown; queued over an hour without a
  slot, cancelled at hand-back. Section 2's breakdown was taken from the default static `probe` (the whole member).

## Open questions / next step

- Exact roots of the Unicode tables: STATIC-TABLES-BY-NEED step 0.
- Whether debian/ already strips libc.a: STATIC-ARCHIVE-NODEBUG step 0.
- Next: dispatch STATIC-ARCHIVE-SPLIT (the pillar) first.
