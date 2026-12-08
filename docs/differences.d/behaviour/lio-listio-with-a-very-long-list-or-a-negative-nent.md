---
order: 2680
---
area: `lio_listio` with a very long list, or a negative `nent`
libniji: Any length works (no `AIO_LISTIO_MAX`; `EAGAIN` only without memory); a negative `nent` is an empty list.
glibc: `nent` -1 is an empty list; not every length or negative value has a defined result.
decision: D-11.8
clauses: `s11_11_c_0`, `s11_11_f_0`
