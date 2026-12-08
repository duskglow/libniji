---
order: 2780
---
area: `pthread_create` under a seccomp filter that answers `mmap` with `EINVAL` for flags it does not list (OpenSSH's preauth sandbox allows `MAP_PRIVATE\|MAP_ANONYMOUS\|MAP_FIXED\|MAP_FIXED_NOREPLACE`)
libniji: Creates the thread: a stack mapping refused for `MAP_NORESERVE\|MAP_STACK` is made again with `MAP_PRIVATE\|MAP_ANONYMOUS` only (the flags change the commit charge and a hint, never the memory); the heap and the name-service cache do the same for `MAP_NORESERVE`. No compatibility option: it would only make thread creation fail while the memory it needs is available, which the contract (a new thread, `s22_1_c_1`) does not ask for.
glibc: Returns an error: the stack mapping asks for `MAP_STACK`, and the refusal stands (black-box probe: oracle `heap_address_space.c sshd-threads`, exit 17; strace shows the refused `mmap`).
decision: D-3.27
clauses: `s22_1_c_1`
