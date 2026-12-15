---
order: 3350
---
area: Small blocks allocated while the process has one thread (heap layout)
libniji: Blocks of up to 1 KiB whose size class has no slab yet are carved side by side, whatever their class, from one 8 KiB packing area, while the process has one thread; once the area is full or a thread exists, each class takes its own slabs as before. A short program's start touches one or two heap pages instead of a page per class plus bitmap pages. The trade-off: inside the area an overflow of one block reaches a neighbour of another size class, where a slab only holds blocks of one class. The heap's metadata stays out of band (the area's map is on a page of its own), and free, `realloc` and `malloc_usable_size` check area blocks as strictly as slab blocks (foreign or interior pointer, double free). No compatibility option: blocks of different sizes side by side is the layout a program already meets under glibc, so there is nothing to restore.
glibc: Places blocks of different sizes side by side throughout the heap.
decision: D-3.35
clauses: `s3_1_f_3`, `s3_1_c_1`
