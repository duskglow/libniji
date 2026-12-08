---
section: changes
---
- **Headers define their macros in the reference's order:** within each header, the macros of one family
  (`IPPROTO_*`, `SIG*`, `RLIMIT_*`, `_SC_*`, ...) now come in the order `cc -E -dD` shows for the reference's
  headers, instead of alphabetical order. Builds that turn `-dD` output into a first-match table read the same
  names: libapparmor's protocol table names protocol 0 `ip` again (its `testcase_unix_02` expects
  `Protocol: ip`).
