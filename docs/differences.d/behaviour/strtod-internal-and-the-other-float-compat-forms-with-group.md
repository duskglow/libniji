---
order: 220
---
area: `__strtod_internal` and the other float compat forms with `group` set, `GROUPING` `3;CHAR_MAX`, an empty group left of the stop (`1,,234`)
libniji: 1234, end 6: the value of the digits, the same as the integer forms (gain: correctness).
glibc: The integer forms give 1234; the float forms give 623 (end 6), a value the digits do not spell.
decision: STRTO-INTERNAL-GROUP-4 (RULING NEEDED); no clause ID: the compat `group` flag has none
clauses: `strto_internal_group_matches_the_reference_record`
