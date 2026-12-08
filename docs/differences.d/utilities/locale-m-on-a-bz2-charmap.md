---
order: 70
---
area: `locale -m` on a `.bz2` charmap
libniji: Lists the file name without `.bz2` only; the `<code_set_name>` of plain and `.gz` charmaps is read in process (ruling #6246). No compatibility option: the installed charmaps are plain or `.gz` (Debian, `locales`), and libniji carries no bzip2 decoder for a format nothing installs.
glibc: Also lists the `<code_set_name>` of a `.bz2` charmap.
decision: ruling #6246; record `records/decisions/D-31/D-31.17.toml`
clauses: `s31_7_g_3`
