---
order: 3240
---
area: `_argp_input`, `_option_is_short`, `_option_is_end` (`<argp.h>`), and the inline forms of `argp_usage` (`<argp.h>`) and `argz_next` (`<argz.h>`) (C 7.1.3, headers slice 17)
libniji: Not defined: the three helper names are reserved to the implementation, and `argp_usage` and `argz_next` are declared as the exported functions only, so a call is always a call of the symbol. No compatibility option: a program has no portable use for a reserved name, and the exported functions give the result the inline forms would.
glibc: `<argp.h>` defines the three helpers, and `argp_usage` and `argz_next` are also defined inline in the optimizing configurations.
decision: D-X.131 (ruling #6480)
clauses: no clause ID (C 7.1.3)
