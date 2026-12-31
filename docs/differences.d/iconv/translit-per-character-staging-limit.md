---
order: 80
---
case: `//TRANSLIT` replacement longer than 64 encoded bytes for a single character
libniji: Stages each character's transliteration in a fixed 64-byte stack buffer (allocation-free, compact `Memo`, D-6.14); an alternative whose encoded form exceeds 64 bytes is skipped like an unencodable one, falling through to the next alternative, `default_missing`, or `EILSEQ`.
glibc: Allocates or streams arbitrarily long `LC_CTYPE` transliteration strings.
clauses: `s6_4_c_1_1`, `s6_4_c_1_3`
