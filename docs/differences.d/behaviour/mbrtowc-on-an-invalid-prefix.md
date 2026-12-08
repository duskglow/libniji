---
order: 60
---
area: `mbrtowc` on an invalid prefix
libniji: Returns `(size_t)-2` only for a prefix that a valid character can complete (§6.2); `-1` at once otherwise.
glibc: Also returns `-2` for some prefixes nothing completes: a UTF-8 surrogate's first two bytes, the old 5- and 6-byte lead bytes `0xF5`–`0xFD`, EUC-JP's lone `0xA0`.
decision: D-6.8
clauses: `s6_2_c_1_3`, `s6_2_c_1_4`
