---
order: 2980
---
area: Short count from a cookie write hook (§12.3, §12.4)
libniji: A hook that returns fewer bytes than asked is called again with the rest until all are written; 0 or -1 fails the write with `ferror` and drops what is pending
glibc: The write stops at the short count: `ferror` is set and the rest of the buffer is dropped (probe cf24d0261c83)
decision: Kept (STDIO-SHORT-IO-2). Gain: no silent data loss when a hook accepts part of a buffer, and one loop for every backing (a descriptor's short `write(2)` is retried too). Flag COMPAT-14 (registered). The hook's `errno` is kept, as glibc does
clauses: s12_3_c_3, s12_4_c_3_1
