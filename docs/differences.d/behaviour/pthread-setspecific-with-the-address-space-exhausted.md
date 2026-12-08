---
order: 190
---
area: `pthread_setspecific` with the address space exhausted
libniji: Succeeds for every key: each thread holds the storage for all its key values from creation. No compatibility option: `ENOMEM` here is a resource failure that POSIX allows but no program can rely on, and libniji succeeds wherever glibc does.
glibc: Succeeds for the first 32 keys created; returns `ENOMEM` for a later key on a thread that has not stored one (spec/behaviour/key-nomem.md).
decision: D-22.15
clauses: `s22_6_f_0`
