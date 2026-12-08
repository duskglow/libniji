---
order: 140
---
area: `dl_iterate_phdr` callbacks and the loader lock (§27.1; phase 14 DL-16c)
libniji: The callback runs with no loader lock held: a `dlopen` in another thread proceeds while it runs, and the running walk lists each object once its `dlopen` publishes it (after relocation and IFUNC resolution, before its constructors); a callback's own `dlopen` returns and the walk visits the new object, as in the reference. `_dl_find_object` takes no lock either. The walk is counted as a reader instead (DL-17, D-27.50 (4), (8), (9)): an object `dlclose` unloads stays mapped until every walk that may see it has left, and a `dlopen` or `dlclose` outside a walk waits for the walks only when too many objects wait to be unmapped (more than a quarter of the table, or any while the table's top is past three quarters). A callback that leaves by `longjmp`, or whose thread exits inside it, stays counted: objects closed afterwards stay mapped, and past that threshold every later `dlopen` and `dlclose` outside a walk waits for ever. Gain: a callback that waits for another thread's `dlopen` cannot deadlock, and a long callback does not hold up loading in other threads. Registered flag (not implemented): COMPAT-28
glibc: The spec says the loader lock is held during the callback (`s27_1_c_8`), so a `dlopen` in another thread waits until the callback returns (cross-thread waiting not probed); a callback's own `dlopen` returns and the running walk visits the new object (black-box probe R-2)
decision: D-27.1; rulings #5394/#5418
clauses: `s27_1_c_8`
