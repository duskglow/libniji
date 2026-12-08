---
order: 100
---
area: Collation order of the generated locales (`strcoll`, `sort`, `ls`)
libniji: CLDR's root collation with spaces, punctuation and symbols shifted to the last level (UTS #10, maxVariable symbol): en_US, de_DE, fr_FR, it_IT, pt_BR, ru_RU and nl_NL order the comparison corpus as the reference does. CLDR's per-language tailorings are not applied yet, so those locales sort by the root: sv_SE puts `å`, `ä`, `ö` with `a` and `o`, es_ES `ñ` with `n`, tr_TR `ç`, `ş`, `ı` with `c`, `s`, `i`; zh_CN, ja_JP and ko_KR put Latin before Han. Every unified ideograph has its own place (UCA implicit weights: Han in code point order after all scripts, CJK Extension A and the supplementary planes included). Bracket-expression ranges beyond ASCII follow the weight order. `Ŀ` sorts after `L·`. The names generated from the probe of the reference's locales (D-31.30) take the root order too, where the reference tailors twelve of them: an_ES, ber_DZ, csb_PL, eo, ik_CA and tl_PH (Latin), crh_UA (ASCII and Latin), gez_ER@abegede and gez_ET@abegede (Ethiopic), cmn_TW (Han), iu_CA and shs_CA (several scripts). No compatibility option: as above, the reference's sources compile unchanged.
glibc: Tailored orders for those languages (zh_CN: Han before Latin); CJK Extension A and supplementary-plane ideographs undefined (ignored but at the last level); its table's line order for bracket ranges (Greek, `ŉ`, `þ` before `A`); `Ŀ` equal to `L·`.
decision: D-31.27, D-31.30
clauses: `s31_8_c_1`
