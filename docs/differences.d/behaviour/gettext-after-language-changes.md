---
order: 2440
---
area: gettext after `LANGUAGE` changes
libniji: Every lookup reads `LANGUAGE` and the locale anew; nothing is cached per msgid.
glibc: A msgid already looked up keeps its earlier translation until `_nl_msg_cat_cntr` moves (`textdomain`, a binding, `setlocale`).
decision: D-7.5 (caching)
clauses: `s7_7_c_0`, `s7_7_c_4`
