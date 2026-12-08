---
order: 80
---
area: Number of loaded objects in one process (§27, phase 14 DL-16a/b; probe P-14, #5321)
libniji: The loader holds at most 512 objects, the start-time objects included; the `dlopen` that would load one more returns NULL with the text `<name>: cannot load more objects`, and the process goes on with the objects it has. Gain: the loader's state is one fixed table, set up without allocation. No compatibility option yet: the capacity is the table's size, so the reference's behaviour comes back with a growable table, not with a switch (maintainer ruling #5321 open)
glibc: 511, 512, 513, 1000 and 2000 distinct objects all open; no fixed limit shows up (black-box probe P-14)
decision: ruling #5321
clauses: `s27_1_c_1`, `s27_1_f_0`
