---
order: 2890
---
area: Library-owned results (`ecvt`, `fcvt`, `qecvt`, `qfcvt`, `l64a`, `tmpnam(NULL)`, `inet_nsap_ntoa`, `rcmd`'s host name, `ttyname`, `ptsname`, `getttyent`, `getusershell`, `p_type` and the resolver's other texts, `gmtime`, `asctime`, `ctime`, `inet_ntoa`, `strerror`, ...)
libniji: One buffer per thread: another thread's call never overwrites a result; the pointer stays valid until the same thread's next call of that function. When a thread's buffer cannot be allocated the call fails: NULL with `ENOMEM` (`strerror`/`strsignal`: a constant text with `ENOMEM`).
glibc: One process-wide buffer per function, shared by all threads; never fails for lack of memory.
decision: D-C0.2, D-8.8 (owner refinement 2026-10-05)
clauses: `s0_6_c0_2_1`, `s0_6_c0_2_0`, `s8_10_c_0`, `s12_12_c_2`, `s19_3_c_0`
