---
section: changes
---
- **ld.so, `PT_TLS` with an empty image (libniji#30):** a program or library whose `PT_TLS` segment has no
  initialisation image (`p_filesz` 0, only zero-initialised thread-local data) starts and opens wherever its `p_vaddr`
  points, as Go's internal linker writes it for every cgo program; it was refused with "the TLS image lies outside the
  object's segments". A non-empty image outside every segment is still refused.
