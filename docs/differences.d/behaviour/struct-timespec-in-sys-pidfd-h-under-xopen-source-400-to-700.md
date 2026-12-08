---
order: 3100
---
area: `struct timespec` in `<sys/pidfd.h>` under `_XOPEN_SOURCE` 400 to 700 without POSIX 2008 (C 7.1, headers slice 9)
libniji: The tag `struct timespec` is visible there, because libniji's one `struct stat` (same size and member offsets in every configuration) has the `st_atim`, `st_mtim` and `st_ctim` members of that type.
glibc: `struct timespec` is not visible in those configurations: `struct stat` there has the `st_atime`, `st_mtime` and `st_ctime` members of type `time_t` only.
decision: No compatibility option: the header text is chosen at compile time and no runtime flag can change it; the layout and size of `struct stat` are identical, and only a program that declares its own `struct timespec` in those configurations after including the header could notice.
clauses: no clause ID
