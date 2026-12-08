---
order: 120
---
area: Locale names offered (`SUPPORTED`, `locale-gen`)
libniji: All 350 source names of the reference are generated (all 509 of its `SUPPORTED` entries): 281 from CLDR, the 65 names whose language CLDR does not cover (listed in the first comment line of `spec/cldr/49/locales.tsv`) with `eo`, `syr` and `tok` from the probe of the reference's locales (D-31.30), and `C` (`C.UTF-8`) as libniji's own definition (D-31.31). The names match; the row records where each source comes from. No compatibility option: as above.
glibc: Offers all 509 entries.
decision: ruling #7767; D-31.27, D-31.30, D-31.31
clauses: `s31_8_c_1`
