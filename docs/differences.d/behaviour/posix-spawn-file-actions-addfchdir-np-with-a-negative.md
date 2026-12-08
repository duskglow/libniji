---
order: 1520
---
area: `posix_spawn_file_actions_addfchdir_np` with a negative descriptor
libniji: `EBADF` when the action is added, like every action that names a descriptor.
glibc: Accepted; the spawn fails in the child.
decision: D-18.3
clauses: `s18_4_c_1`
