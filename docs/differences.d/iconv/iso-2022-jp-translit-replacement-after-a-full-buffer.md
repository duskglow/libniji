---
order: 70
---
case: ISO-2022-JP `//TRANSLIT`: a replacement that needs the return to ASCII when the output room ends after the escape (for example "あ€" into four bytes)
libniji: Writes `ESC ( B` and stops with `E2BIG`; the next call writes the replacement (`EUR`), so the output is well-formed ISO-2022-JP and decodes to the same text (D-6.22). No compatibility option: the other output decodes as different characters.
glibc: The next call writes the replacement without the escape, in the JIS X 0208 set.
clauses: `s6_4_c_3`, `s6_4_f_1`
