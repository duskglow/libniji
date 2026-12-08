---
order: 2340
---
area: `syslog` over a stream `/dev/log` whose peer closes in the middle of a record
libniji: Sends the cut record again, whole, on the new connection (the retry-once rule of §26.1); the next record follows it. The record is not lost.
glibc: Sends only the next record on the new connection; the cut record is not sent again.
decision: D-26.1 (#2052; compat flag: COMPAT-17, registered)
clauses: `s26_1_c_2` (`syslog_stream_reader_closing_mid_record`)
