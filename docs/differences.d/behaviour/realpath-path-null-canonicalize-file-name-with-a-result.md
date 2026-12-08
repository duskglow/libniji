---
order: 2140
---
area: `realpath(path, NULL)`, `canonicalize_file_name` with a result longer than `PATH_MAX`
libniji: The path is returned (no length limit; a caller buffer still holds at most `PATH_MAX`).
glibc: `ENAMETOOLONG`, except `realpath(".", NULL)`.
decision: D-13.5
clauses: `s13_8_c_1`, `s13_8_c_2`, `s13_8_f_0`
