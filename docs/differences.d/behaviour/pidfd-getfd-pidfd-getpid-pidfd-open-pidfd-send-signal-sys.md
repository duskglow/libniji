---
order: 3080
---
area: `pidfd_getfd`, `pidfd_getpid`, `pidfd_open`, `pidfd_send_signal` (`<sys/pidfd.h>`) and the `td_*` functions of `<thread_db.h>` called from C++ (C 7.1, headers slice 9; the `ps_*` callbacks of `<proc_service.h>` have C linkage on both)
libniji: Declared with C linkage in C++ as well, so a C++ program's call or address-of refers to the plain symbol `pidfd_open`, `td_ta_new`, and so on.
glibc: The C++ declarations have C++ linkage: a C++ program refers to a mangled name (`_Z10pidfd_openij`) that no library exports.
decision: No compatibility option: the mangled names are exported by no library, so a C++ program that refers to one could never link, with libniji or the reference; nothing can depend on the difference.
clauses: no clause ID
