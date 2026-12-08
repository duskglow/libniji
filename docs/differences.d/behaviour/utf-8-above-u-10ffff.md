---
order: 2830
---
area: UTF-8 above `U+10FFFF`
libniji: `F4 90 80 80` and beyond are `EILSEQ` (§6.2: values above `0x10FFFF` are rejected; RFC 3629), in `mbrtowc` and in the wide stream reads (`fgetwc`, `getwchar`, a `ccs=UTF-8` stream): `WEOF` with `EILSEQ` and the error indicator, the bytes left for the byte reads (D-12.27).
glibc: `mbrtowc` and the wide stream reads decode `F4 90 80 80` as `0x110000`.
decision: spec §6.2 (validation T18); RFC 3629
clauses: `s6_2_f_1`
