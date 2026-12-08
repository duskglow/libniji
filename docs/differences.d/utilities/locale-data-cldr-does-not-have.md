---
order: 110
---
area: Locale data CLDR does not have
libniji: `LC_NAME`, `LC_ADDRESS` and `LC_TELEPHONE` hold the reference's values, taken by a black-box probe of its compiled locales (D-31.30), as do all categories but `LC_CTYPE` and `LC_COLLATE` of every generated name (decision #7890), and `LC_CTYPE` takes the probed differences from en_US's (U+1361 ETHIOPIC WORDSPACE in class `space` for the sixteen Ethiopic names, dotted and dotless i for az_AZ, crh_UA, ku_TR, tr_CY, tr_TR and tt_RU@iqtelif); ja_JP has no classes `jspace`, `jhira`, `jkata`, `jkanji` and `jdigit` and the maps `tojhira` and `tojkata` (`wctype` and `wctrans` return 0 for them); `LC_CTYPE` transliterates by the probed shared table and the Unicode decompositions (`“` to `"`, `€` to `EUR`, `é` to `e`, D-31.33), not by the tables some locales have of their own (see the row above); `LC_IDENTIFICATION` names libniji. Left empty rather than invented (D-31.27); a permissive source for each is a roadmap item. No compatibility option: as above.
glibc: Fills these from its own data (the ja_JP classes and maps, the transliteration tables of its own).
decision: D-31.27, D-31.30, D-31.33
clauses: `s31_8_c_1`
