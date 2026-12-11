---
section: changes
---
- Process start-up makes one fewer system call: the allocator asks which NUMA nodes the process may use
  (`get_mempolicy`) on its first slow path, or just before the program installs a seccomp filter, and no
  longer at every start. Under Docker's default seccomp profile, which refuses that call, a program that
  does not allocate now makes no refused call.
