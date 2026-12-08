---
order: 2270
---
area: `fs_type` of `getfsent` and friends
libniji: The last of `rw`, `rq`, `ro`, `sw`, `xx` among the options, since a later option overrides an earlier one (mount(8)): `rw,ro` is `ro`.
glibc: The first present in the fixed order `rw`, `rq`, `ro`, `sw`, `xx`: `rw,ro` is `rw`.
decision: D-13.15
clauses: `s13_13_c_4`
