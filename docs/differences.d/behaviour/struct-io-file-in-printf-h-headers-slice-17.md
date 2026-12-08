---
order: 3250
---
area: `struct _IO_FILE` in `<printf.h>` (headers slice 17)
libniji: The header defines the complete structure, so `sizeof (FILE)` and the members of the layout table are usable wherever `FILE` is visible. No compatibility option: a complete type accepts every program that the incomplete tag accepts.
glibc: `<printf.h>` shows only the typedef name `FILE` and the incomplete tag.
decision: D-X.131
clauses: no clause ID (C 6.2.5)
