---
section: changes
---
- **Dynamic start-up (D-27.115):** the loader hashes each relocation's symbol name eight bytes at a time;
  dynamically linked programs start with 2-3.6% fewer user instructions (gzip, printf, bash, ls, gawk).
