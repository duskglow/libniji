---
order: 400
---
area: `getopt` after the caller replaces `argv[optind]` with another string mid-cluster
libniji: Reads the element as it is now: one shorter than the position in the cluster is read again from its start, at the same index.
glibc: Goes on reading the string it was reading. (Cut in place, both read the element again from its start.)
decision: D-1.6; COMPAT-7
clauses: `s1_6_c_0`, core `element_cut_under_the_cursor_is_read_again`
