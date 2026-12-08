---
section: changes
---
- **`malloc` and `pthread_create` work inside seccomp sandboxes such as OpenSSH's preauth sandbox:** sshd-auth's
  filter refuses `mmap` calls whose flags it does not list, and every heap mapping asked for `MAP_NORESERVE`, so once
  the preauth child's heap had to grow, `malloc` returned NULL and every ssh login failed before authentication
  ("assemble_algorithms: macs: memory allocation failed [preauth]"; reported by Aqours on their alpha image). A heap,
  thread-stack or name-service-cache mapping refused that way is now made without its optional flags. After start-up
  the allocator makes only the calls a sandbox expects of an allocator: it no longer sets a NUMA node preference
  (`mbind`; pages are placed where they are first touched, as before for a single node), and it reads the
  address-space limit and the allowed NUMA nodes once at start-up instead of at its first use. Only a real
  out-of-memory makes `malloc` return NULL there.
