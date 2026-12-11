# STATIC-TABLES-BY-NEED: internal charset conversions reach only the locale codec, not every iconv codec

Id: STATIC-TABLES-BY-NEED
Kind: code
Priority: 55
Size: M
Model: opus
Effort: high
Stacks-on: STATIC-ARCHIVE-SPLIT (its effect is only visible in an ordinary static link after the split; before it,
measure with `--gc-sections`)
Premise: STATIC-LINK-PULL (docs/plans/STATIC-LINK-PULL-DESIGN.md 1.4): under `--gc-sections`, `printf`, `sort` and
`cut` keep the iconv CJK and JIS tables (about 640 KB) and the Unicode tables (about 300 KB). gettext's engine
(`crates/legacy/src/intl.rs`) converts through the full iconv dispatch. Step 0: confirm each root with
rust-lld `--gc-sections --why-live=<table>` on the kit's link line (the planning run's job never got a slot), and
check whether any kit program calls `iconv_open` itself (gnulib `unicodeio`).

## The change

Design L3: internal users that only convert between the locale's charset and UTF-8 call the locale codec, never
the by-name dispatch over every codec (the D-6.21 shape, extended to gettext and to whatever `--why-live` names for
the Unicode tables). Only `iconv_open`/`iconv` and `,ccs=` streams reach the full dispatch. No behaviour change.

## Bar

- Text of each kit static program: down by the tables its `--why-live` chains named (projected about 640 KB for
  gettext users), no program larger.
- Per-call counts of the gettext and iconv rows and start-up counts: no row worse.
- A link test in the D-6.21 style per cut chain (a gettext-only program keeps no `cjk` section; an `iconv_open`
  control keeps them); plants: the by-name call restored.
