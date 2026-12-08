---
order: 1150
---
area: `ruserpass` on `.netrc`
libniji: Follows `netrc(5)`: skips `account` values, ends a `macdef` body at a blank line, accepts `password` before `login`.
glibc: Reports `account` as unknown and parses `macdef` bodies as entries.
decision: D-15.4
clauses: no clause ID (§15.8 `ruserpass`), `s15_8_c_4`
