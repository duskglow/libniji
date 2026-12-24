---
section: changes
---
- **`memset` picks `rep stosb` by CPU class:** on Skylake-SP-class CPUs (ERMS, AVX2, AVX-512F, no FSRM)
  fills below 2,560 bytes and from 36 KiB up to 1 MiB use the AVX2 fill, which measured faster there
  both cache-hot and at a cold destination; other CPUs keep `rep stosb` from 1,280 bytes.
  `niji.cpu.rep_stosb_threshold` (and `glibc.cpu.x86_rep_stosb_threshold`) still sets the start, with
  no vector range above it.
