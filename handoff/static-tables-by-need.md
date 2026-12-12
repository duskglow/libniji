# STATIC-TABLES-BY-NEED handoff

Branch task/static-tables-by-need-2 (continues task/static-tables-by-need), stacked on task/static-archive-split-4
(b48f812e0). The content is in docs/plans/STATIC-LINK-PULL-DESIGN.md (1.4, L3, order). There is no code change.

## Result

The premise is false. Challenge #11439 was answered (A): close L3 as measured and hand back with no code change.

Step 0 (mei job static-tables-by-need-step0b; script ~/work/STATIC-TABLES-BY-NEED/step0.sh, outputs in
~/work/STATIC-TABLES-BY-NEED/step0/: *.why chains, *.gc links) ran rust-lld `--gc-sections --why-live` on the kit
recipe link lines against the split release products 2a3ea1a45.

- Kept tables (nm -S of the gc links, one count per address; run 2 recount):
  - 15 kit programs keep the same 28 symbols, 1 069 778 B (table rows 1 032 541 + index tables 37 237);
  - make keeps 985 298 B (no class_words tables: no iswprint);
  - gzip keeps 168 832 B (collate ASCII_POOL + 3 class_words tables; no fopen, gettext or iconv_open);
  - gawk is not counted (its lld link fails, below).
- Run 1's 1 802 881 / 253 312 summed nm over names. That double-counts every split table (`__niji_split.*`
  alias at the same address) and adds charmap_alias code (1 134 B). Run 1's CJK row (550 820) was also off by
  224: CODES+CELLS+PAGES = 340 096 + 198 212 + 12 288 = 550 596 (source array sizes agree).
- CJK and JIS tables (about 640 KB) come through `Conv::convert` from three roots, each taking a charset name at run
  time: (1) fopen's `,ccs=` arm (D-6.21; lld reports setmntent -> fopen in sort and du, fopen in wc, gettext in the other twelve),
  (2) gettext `intl::converted` (the chain lld reports in printf, make, cut, ls, tar, bash), (3) iconv_open.
- Unicode: LEAVES via iswprint (quotearg; not in make), STAGE2/POOL via sscanf -> wclasses, DECOMP via
  Conv::convert -> derived_translit. All are legitimate uses.

## Decisions in force

- (C), static-only codecs gated on iconv_open: not taken (static must not differ from dynamic).
- (B), codec tables as installed data: an option in the design doc, not started; the owner sets the direction.

## Not to redo

The why-live run and the address-deduplicated recount (both on the step0 outputs above).

## Open

- INFORMATIONAL: the rust-lld static link of gawk with libm.a fails: "relocation refers to a discarded section:
  .data.rel.ro.niji_once" (libm-archive.o .eh_frame). GNU ld links it.
- INFORMATIONAL (review note, outside this leg's scope): crates/legacy/src/stdio_compat.rs ConvertFn comment and
  D-6.21 imply that only `,ccs=` users carry the codecs. In fact every program that links fopen carries them.

## Next step

None for this story. Option (B) needs an owner decision before any brief.
