---
order: 3040
---
area: `__STDC_ISO_10646__` (`<stdc-predef.h>`, libniji's own headers; C 6.10.8.2)
libniji: `202309L`: the ISO/IEC 10646 edition of Unicode 15.1, the version of libniji's character tables (`spec/unicode/`, `headers/iso10646.tsv`), so `wchar_t` values follow the repertoire the classification and case functions implement. Generated from those tables; it moves with them. No compatibility option: the macro states which repertoire the implementation supports, and an older value would misstate libniji's own tables.
glibc: `201706L`.
decision: D-X.113 (SL-HEADERS-S05; plan/headers.md section 0)
clauses: no clause ID (C 6.10.8.2)
