# STATIC-TABLES-BY-NEED handoff

Branch task/static-tables-by-need, stacked on task/static-archive-split-4 (b48f812e0). The only commit with
content is 50cf274ed, a correction to docs/plans/STATIC-LINK-PULL-DESIGN.md (1.4, L3, order). There is no code change.

## Result

The premise is false. Challenge #11439 was answered (A): close L3 as measured and hand back with no code change.

Step 0 (mei job static-tables-by-need-step0b; step0 was rc 1 only for the gawk lld link below, script ~/work/STATIC-TABLES-BY-NEED/step0.sh, outputs in
~/work/STATIC-TABLES-BY-NEED/step0/: *.why chains, *.gc links) ran rust-lld `--gc-sections --why-live` on the kit
recipe link lines with the split release products 2a3ea1a45 (code identical to b48f812e0 apart from the plan doc).

- Every kit program except gzip keeps 1 802 881 B of tables. gzip keeps 253 312 B and has no fopen.
- CJK and JIS tables (about 640 KB) come through `Conv::convert` from three roots, each taking a charset name at run
  time: (1) fopen's `,ccs=` arm (D-6.21's value is taken inside fopen; first chain in sort, printf and make via
  setmntent), (2) gettext `intl::converted` (catalog header charset, bind_textdomain_codeset; live in every NLS
  program), (3) iconv_open: gnulib unicodeio (live in printf), bash lib/sh/unicode.o, tar utf8.o.
- Unicode: LEAVES via iswprint (quotearg), STAGE2/POOL via sscanf -> wclasses (C.UTF-8), DECOMP via
  Conv::convert -> derived_translit. All are legitimate uses.

## Decisions in force

- (C), static-only codecs gated on iconv_open: not taken (coordinator: static must not differ from dynamic).
- (B), codec tables as installed data: recorded in the design doc as an option with gain and trust cost. Not
  started; the owner sets the direction.

## Not to redo

The why-live run. Its chains are in the step0 outputs above.

## Open

- INFORMATIONAL: the rust-lld static link of gawk with libm.a fails with "relocation refers to a discarded section:
  .data.rel.ro.niji_once" (libm.a(libm-archive.o) .eh_frame+0x2304e). GNU ld links it (kitcounts). This is an lld
  user's static link of libm and is outside this story.

## Next step

None for this story. Option (B) needs an owner decision before any brief.
