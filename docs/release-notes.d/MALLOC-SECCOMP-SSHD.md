---
section: changes
---
- **`malloc` works inside OpenSSH's preauth sandbox:** sshd-auth's seccomp filter refuses `mmap` calls whose flags
  it does not list, and every heap mapping asked for `MAP_NORESERVE`, so once the preauth child's heap had to grow,
  `malloc` returned NULL and every ssh login failed before authentication ("assemble_algorithms: macs: memory
  allocation failed [preauth]"; reported by Aqours on their alpha image). A heap mapping refused that way is now made
  without the flag, and from then on the heap makes no optional calls such a filter may kill (its NUMA node
  preference and its address-space limit check). Only a real out-of-memory makes `malloc` return NULL there.
