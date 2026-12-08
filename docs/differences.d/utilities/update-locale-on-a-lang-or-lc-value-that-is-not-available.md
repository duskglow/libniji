---
order: 140
---
area: `update-locale` on a `LANG` or `LC_*` value that is not available
libniji: The `*** update-locale: Error: invalid locale settings:` line lists the active settings in the order of the file, then status 255 and the file unchanged; no further lines. No compatibility option: the lines it omits are diagnostics of a check program, not part of the interface (update-locale(8)).
glibc: The same line lists the settings in another order, followed by a block between `----------` lines holding the check program's own messages (probe of trixie's `locales` 2.41).
decision: D-31.37
clauses: `s31_14_c_2`
