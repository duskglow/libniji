---
order: 1110
---
area: `inet_neta` with interior zero bytes
libniji: Every byte after the leading zeros (`0x0a000100` gives `10.0.1.0`); needs only the text's size.
glibc: Drops every zero byte (`10.1`), and needs 12 bytes for `10.1.2.3`.
decision: D-15.2
clauses: no clause ID (§15.3 `inet_neta`)
