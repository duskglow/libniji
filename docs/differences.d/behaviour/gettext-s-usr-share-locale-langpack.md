---
order: 2590
---
area: gettext's `/usr/share/locale-langpack`
libniji: Now follows glibc (owner ruling 2026-10-22, #411): for `LC_MESSAGES`, after every variant of a `LANGUAGE` element in the domain's directory (whatever the binding), the same variants under `/usr/share/locale-langpack`, then the next element.
glibc: Same (probed on Ubuntu's build; a distribution addition).
decision: D-7.5
clauses: `s7_7_c_3`
