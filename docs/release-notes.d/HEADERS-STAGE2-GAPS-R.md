---
section: changes
---
- **Headers:** `<sys/rseq.h>` declares the loader's registration objects `__rseq_offset` (`const ptrdiff_t`),
  `__rseq_size` and `__rseq_flags` (`const unsigned int`). Where the kernel's `<linux/rseq.h>` is installed it now
  includes it and takes the kernel's `struct rseq`, `struct rseq_cs` and the `rseq` enumerations
  (`RSEQ_FLAG_UNREGISTER`, `RSEQ_CS_FLAG_*`); without it, it defines those enumerations and the two structures itself
  (32 bytes, 32-aligned, the kernel's offsets). llvm-19's `llvm-exegesis` compiles.
