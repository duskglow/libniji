---
order: 2960
---
area: gettext after a catalog file is replaced (§7.7)
libniji: A loaded catalog is checked against its file (one `stat`: device, inode, size, modification time) at most once per second, and at once after `setlocale` or a `textdomain`, `bindtextdomain` or `bind_textdomain_codeset` that changes its value (the same value again changes nothing, owner ruling 2026-10-23); a replaced one is loaded again. The same for every form (`gettext`, `dgettext`, `dcgettext` and the `n` forms).
glibc: Never re-read by any form, also after 1.1 s, `textdomain`, `bind_textdomain_codeset`, `setlocale` to the same or another name and back, a changed `LANGUAGE` or `bindtextdomain` with the same directory string (probed 2026-10-05); only a binding string spelled differently loads it again.
decision: D-7.12 (owner ruling 2026-10-05)
clauses: `s7_7_c_0`, `s7_7_g_0`
