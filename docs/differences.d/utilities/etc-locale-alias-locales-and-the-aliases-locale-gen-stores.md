---
order: 130
---
area: `/etc/locale.alias` (`locales`) and the aliases `locale-gen` stores
libniji: Ships with comments only, so the archive `locale-gen` builds holds the selected names and no alias names (`locale -a` lists `de_DE.utf8`, not `deutsch` or `german`). No compatibility option: the reference's alias list is its own data, not a specification; whether libniji derives aliases from another source is an open ruling (UTIL-LOCALE-GEN hand-back).
glibc: The file lists language-name aliases (`deutsch de_DE.ISO-8859-1`), and the archive also holds those that resolve to a compiled locale (probe of trixie's `locales` 2.41, D-31.37).
decision: D-31.37
clauses: `s31_14_c_2`
