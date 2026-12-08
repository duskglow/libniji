---
order: 2330
---
area: `syslog` over a stream `/dev/log` with a NUL in the message
libniji: The text ends at its first NUL, so each record is one NUL-terminated frame.
glibc: Sends the NUL and the bytes after it, which the receiver reads as a second record without a header.
decision: D-26.1
clauses: `s26_1_c_2`
