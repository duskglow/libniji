---
order: 2500
---
area: Plural forms of a translation converted to a codeset with NUL bytes (`UTF-16LE`)
libniji: The forms are found in the stored translation and each is converted on its own: `ngettext` returns the right form.
glibc: Splits the converted text at its first NUL byte, inside the first character: the second form is a fragment.
decision: D-7.5
clauses: `s7_7_c_2`, `s7_7_c_3`
