---
order: 340
---
area: `fmtmsg` with `MM_CONSOLE`
libniji: Writes `/dev/console`, as the spec names; an unprivileged caller gets `MM_NOCON`.
glibc: Sends the message through `syslog`; never reports a failure.
decision: D-2.6 (spec over reference, §1.4)
clauses: `s2_6_c_0`, `s2_6_c_1`, `s2_6_f_0`
