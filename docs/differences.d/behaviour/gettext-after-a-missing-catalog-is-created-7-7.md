---
order: 2970
---
area: gettext after a missing catalog is created (§7.7)
libniji: A missing catalog path is tried again at most once per second, and at once after `setlocale` or a `textdomain`, `bindtextdomain` or `bind_textdomain_codeset` that changes its value: a catalog installed while the program runs is found within a second. The same value set again does no file-system work and keeps the resolved search (owner ruling 2026-10-23, #1056). Gain: catalogs installed later are used without a restart.
glibc: The miss is kept: not found after 1.2 s, `bindtextdomain` with the same string, binding another directory and back, `textdomain`, `bind_textdomain_codeset`, or `setlocale` to the same name or C and back (probed 2026-10-23); only a binding string spelled differently finds it.
decision: D-7.12 (owner rulings 2026-10-05, 2026-10-23)
clauses: `s7_7_c_3_bound_later`, `s7_7_c_3_rebind_unchanged`
